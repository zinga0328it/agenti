use ed25519_dalek::SigningKey;
use identity_broker::{
    Broker, Challenge, Credential, Error as BrokerError, Identity, IssuedCredential, Kind,
};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::PermissionsExt;
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc,
    time::Duration,
};
use zeroize::{Zeroize, Zeroizing};

const MAX_FRAME: usize = 128 * 1024;
const MAX_REQUEST: usize = 32 * 1024;
const CHALLENGE_LIFETIME: i64 = 5 * 60;
const MAX_CONCURRENT: usize = 16;
const INPUT_TIMEOUT: Duration = Duration::from_secs(10);
const OUTPUT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WireKind {
    Node,
    Agent,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WireIdentity {
    kind: WireKind,
    name: String,
}

impl WireIdentity {
    fn into_identity(self) -> Result<Identity, DispatchError> {
        let kind = match self.kind {
            WireKind::Node => Kind::Node,
            WireKind::Agent => Kind::Agent,
        };
        Identity::new(kind, &self.name).map_err(|_| DispatchError::Rejected)
    }
}

impl From<Identity> for WireIdentity {
    fn from(identity: Identity) -> Self {
        Self {
            kind: match identity.kind {
                Kind::Node => WireKind::Node,
                Kind::Agent => WireKind::Agent,
            },
            name: identity.name,
        }
    }
}

#[derive(Deserialize)]
#[serde(transparent)]
struct SecretText(String);

impl Serialize for SecretText {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl Drop for SecretText {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Challenge {
        identity: WireIdentity,
    },
    Authenticate {
        identity: WireIdentity,
        nonce: String,
        expires_at: i64,
        signature: SecretText,
    },
    Authorize {
        credential: SecretText,
        nonce: String,
        request: SecretText,
        signature: SecretText,
    },
    AaaLabPermit {
        credential: SecretText,
        nonce: String,
        specialist: String,
        operation: String,
        payload: SecretText,
        signature: SecretText,
    },
    Revoke {
        credential: SecretText,
        nonce: String,
        signature: SecretText,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Response {
    Challenge {
        identity: WireIdentity,
        nonce: String,
        expires_at: i64,
    },
    Issued {
        credential: SecretText,
        expires_at: i64,
    },
    Authorized {
        identity: WireIdentity,
        replacement: Option<Issued>,
    },
    AaaLabPermitIssued {
        identity: WireIdentity,
        permit: identity_broker::AaaLabPermit,
        replacement: Option<Issued>,
    },
    Rejected,
    Revoked,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Issued {
    credential: SecretText,
    expires_at: i64,
}

impl From<IssuedCredential> for Issued {
    fn from(issued: IssuedCredential) -> Self {
        Self {
            credential: SecretText(hex::encode(issued.credential.as_bytes())),
            expires_at: issued.expires_at,
        }
    }
}

#[derive(Debug)]
enum DispatchError {
    Rejected,
    Internal,
    Output,
}

fn broker_error(error: BrokerError) -> DispatchError {
    match error {
        BrokerError::Rejected | BrokerError::InvalidIdentity => DispatchError::Rejected,
        _ => DispatchError::Internal,
    }
}

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], DispatchError> {
    let bytes = Zeroizing::new(hex::decode(value).map_err(|_| DispatchError::Rejected)?);
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| DispatchError::Rejected)
}

fn decode_secret_hex(value: &SecretText) -> Result<Zeroizing<Vec<u8>>, DispatchError> {
    hex::decode(&value.0)
        .map(Zeroizing::new)
        .map_err(|_| DispatchError::Rejected)
}

fn canonical_request(recipient: &str, operation: &str, context: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut request = b"ale/request/v1\0".to_vec();
    for field in [recipient.as_bytes(), operation.as_bytes(), context, payload] {
        request.extend_from_slice(&(field.len() as u64).to_be_bytes());
        request.extend_from_slice(field);
    }
    request
}

fn valid_canonical_request(request: &[u8]) -> bool {
    if request.len() > MAX_REQUEST || !request.starts_with(b"ale/request/v1\0") {
        return false;
    }
    let mut cursor = b"ale/request/v1\0".len();
    let mut text_fields = Vec::with_capacity(2);
    for index in 0..4 {
        let Some(length_bytes) = request.get(cursor..cursor.saturating_add(8)) else {
            return false;
        };
        let Ok(length_bytes) = <[u8; 8]>::try_from(length_bytes) else {
            return false;
        };
        cursor += 8;
        let Ok(length) = usize::try_from(u64::from_be_bytes(length_bytes)) else {
            return false;
        };
        let Some(end) = cursor.checked_add(length) else {
            return false;
        };
        let Some(field) = request.get(cursor..end) else {
            return false;
        };
        if index < 2 {
            let Ok(value) = std::str::from_utf8(field) else {
                return false;
            };
            if value.is_empty() {
                return false;
            }
            text_fields.push(value);
        }
        cursor = end;
    }
    cursor == request.len() && text_fields.len() == 2
}

fn dispatch(
    broker: &mut Broker,
    frame: &[u8],
    permit_signing_key: Option<&SigningKey>,
) -> Result<Response, DispatchError> {
    if frame.len() > MAX_FRAME
        || !frame.ends_with(b"\n")
        || frame[..frame.len() - 1].contains(&b'\n')
    {
        return Err(DispatchError::Rejected);
    }
    let request: Request =
        serde_json::from_slice(&frame[..frame.len() - 1]).map_err(|_| DispatchError::Rejected)?;
    match request {
        Request::Challenge { identity } => {
            let identity = identity.into_identity()?;
            let challenge = broker.challenge(&identity).map_err(broker_error)?;
            Ok(Response::Challenge {
                identity: challenge.identity.into(),
                nonce: hex::encode(challenge.nonce),
                expires_at: challenge.expires_at,
            })
        }
        Request::Authenticate {
            identity,
            nonce,
            expires_at,
            signature,
        } => {
            let identity = identity.into_identity()?;
            let now = current_time()?;
            if expires_at <= now || expires_at > now.saturating_add(CHALLENGE_LIFETIME) {
                return Err(DispatchError::Rejected);
            }
            let nonce = decode_hex::<32>(&nonce)?;
            let signature = decode_hex::<64>(&signature.0)?;
            let challenge = Challenge {
                identity,
                nonce,
                expires_at,
            };
            let issued = broker
                .authenticate(&challenge, &signature)
                .map_err(broker_error)?;
            Ok(Response::Issued {
                credential: SecretText(hex::encode(issued.credential.as_bytes())),
                expires_at: issued.expires_at,
            })
        }
        Request::Authorize {
            credential,
            nonce,
            request,
            signature,
        } => {
            let credential = Credential::from_bytes(decode_hex::<32>(&credential.0)?);
            let nonce = decode_hex::<32>(&nonce)?;
            let request = decode_secret_hex(&request)?;
            let signature = decode_hex::<64>(&signature.0)?;
            let revoke_request = canonical_request("zinga", "revoke_credential", &[], &[]);
            if !valid_canonical_request(&request) || request.as_slice() == revoke_request {
                return Err(DispatchError::Rejected);
            }
            let authorization = broker
                .authorize_request(&credential, nonce, &request, &signature)
                .map_err(broker_error)?;
            Ok(Response::Authorized {
                identity: authorization.identity.into(),
                replacement: authorization.replacement.map(Into::into),
            })
        }
        Request::AaaLabPermit {
            credential,
            nonce,
            specialist,
            operation,
            payload,
            signature,
        } => {
            let credential = Credential::from_bytes(decode_hex::<32>(&credential.0)?);
            let nonce = decode_hex::<32>(&nonce)?;
            let payload = decode_secret_hex(&payload)?;
            let signature = decode_hex::<64>(&signature.0)?;
            let signing_key = if let Some(signing_key) = permit_signing_key {
                signing_key.clone()
            } else {
                let private_path = Path::new("/etc/ale-swarm/zinga/aaa-permit-signing.key.hex");
                let public_path = Path::new("/etc/ale-swarm/zinga/aaa-permit-signing.pub.hex");
                let metadata = fs::metadata(private_path).map_err(|_| DispatchError::Internal)?;
                if metadata.permissions().mode() & 0o077 != 0 || !metadata.is_file() {
                    return Err(DispatchError::Internal);
                }
                let private_hex =
                    fs::read_to_string(private_path).map_err(|_| DispatchError::Internal)?;
                let private_bytes =
                    hex::decode(private_hex.trim()).map_err(|_| DispatchError::Internal)?;
                let private_bytes: [u8; 32] = private_bytes
                    .as_slice()
                    .try_into()
                    .map_err(|_| DispatchError::Internal)?;
                let key = SigningKey::from_bytes(&private_bytes);
                let public_hex =
                    fs::read_to_string(public_path).map_err(|_| DispatchError::Internal)?;
                let public_bytes =
                    hex::decode(public_hex.trim()).map_err(|_| DispatchError::Internal)?;
                if public_bytes.as_slice() != key.verifying_key().to_bytes().as_slice() {
                    return Err(DispatchError::Internal);
                }
                key
            };
            let authorization = broker
                .authorize_aaa_lab_permit(
                    &credential,
                    nonce,
                    &specialist,
                    &operation,
                    payload.as_ref(),
                    &signature,
                    &signing_key,
                )
                .map_err(broker_error)?;
            Ok(Response::AaaLabPermitIssued {
                identity: authorization.identity.into(),
                permit: authorization.permit,
                replacement: authorization.replacement.map(Into::into),
            })
        }
        Request::Revoke {
            credential,
            nonce,
            signature,
        } => {
            let credential = Credential::from_bytes(decode_hex::<32>(&credential.0)?);
            let nonce = decode_hex::<32>(&nonce)?;
            let signature = decode_hex::<64>(&signature.0)?;
            broker
                .revoke_authenticated_credential(&credential, nonce, &signature)
                .map_err(broker_error)?;
            Ok(Response::Revoked)
        }
    }
}

fn current_time() -> Result<i64, DispatchError> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| DispatchError::Internal)?
        .as_secs();
    i64::try_from(seconds).map_err(|_| DispatchError::Internal)
}

fn response_frame(
    broker: &mut Broker,
    frame: &[u8],
    permit_signing_key: Option<&SigningKey>,
) -> Result<Zeroizing<Vec<u8>>, DispatchError> {
    let response = match dispatch(broker, frame, permit_signing_key) {
        Ok(response) => response,
        Err(DispatchError::Rejected) => Response::Rejected,
        Err(error) => return Err(error),
    };
    let mut output =
        Zeroizing::new(serde_json::to_vec(&response).map_err(|_| DispatchError::Output)?);
    output.push(b'\n');
    if output.len() > MAX_FRAME {
        return Err(DispatchError::Output);
    }
    Ok(output)
}

fn slot_directory(path: &Path) -> Result<PathBuf, ()> {
    let path = if path.exists() {
        fs::canonicalize(path).map_err(|_| ())?
    } else {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::canonicalize(parent)
            .map_err(|_| ())?
            .join(path.file_name().ok_or(())?)
    };
    let mut name = path.into_os_string();
    name.push(".slots");
    Ok(PathBuf::from(name))
}

fn acquire_slot(path: &Path) -> Result<Option<File>, ()> {
    let directory = slot_directory(path)?;
    fs::create_dir_all(&directory).map_err(|_| ())?;
    for slot in 0..MAX_CONCURRENT {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(slot.to_string()))
            .map_err(|_| ())?;
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) => continue,
            Err(TryLockError::Error(_)) => return Err(()),
        }
    }
    Ok(None)
}

fn write_output(output: Zeroizing<Vec<u8>>) -> Result<(), ()> {
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let result = std::io::stdout().write_all(&output);
            let _ = sender.send(result);
        })
        .map_err(|_| ())?;
    receiver
        .recv_timeout(OUTPUT_TIMEOUT)
        .map_err(|_| ())?
        .map_err(|_| ())
}

fn run() -> Result<(), ()> {
    let path = PathBuf::from(std::env::var_os("ZINGA_IDENTITY_BROKER_DB").ok_or(())?);
    let Some(_slot) = acquire_slot(&path)? else {
        return write_output(Zeroizing::new(b"{\"status\":\"rejected\"}\n".to_vec()));
    };
    let mut broker = Broker::open(&path).map_err(|_| ())?;
    match broker.admit_wire_request() {
        Ok(()) => {}
        Err(BrokerError::Rejected) => {
            return write_output(Zeroizing::new(b"{\"status\":\"rejected\"}\n".to_vec()));
        }
        Err(_) => return Err(()),
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let mut frame = Zeroizing::new(Vec::new());
            let result = std::io::stdin()
                .take((MAX_FRAME + 1) as u64)
                .read_to_end(&mut frame)
                .map(|_| frame);
            let _ = sender.send(result);
        })
        .map_err(|_| ())?;
    let frame = receiver
        .recv_timeout(INPUT_TIMEOUT)
        .map_err(|_| ())?
        .map_err(|_| ())?;

    let output = response_frame(&mut broker, &frame, None).map_err(|_| ())?;
    write_output(output)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(()) => {
            eprintln!("identity broker request failed");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use identity_broker::{challenge_message, request_message};
    use tempfile::tempdir;

    fn test_broker() -> (tempfile::TempDir, Broker, Identity, SigningKey) {
        let dir = tempdir().unwrap();
        let mut broker = Broker::open(dir.path().join("broker.sqlite")).unwrap();
        let identity = Identity::new(Kind::Agent, "ale_test").unwrap();
        let key = SigningKey::from_bytes(&[33; 32]);
        broker
            .register(&identity, key.verifying_key().to_bytes())
            .unwrap();
        (dir, broker, identity, key)
    }

    fn frame(json: &str) -> Vec<u8> {
        format!("{json}\n").into_bytes()
    }

    fn response(broker: &mut Broker, request: &str) -> Response {
        let output = response_frame(broker, &frame(request), None)
            .unwrap_or_else(|error| panic!("internal test error: {error:?}"));
        assert!(output.ends_with(b"\n"));
        serde_json::from_slice(&output).unwrap()
    }

    fn challenge_wire(identity: &Identity) -> String {
        let kind = match identity.kind {
            Kind::Node => "node",
            Kind::Agent => "agent",
        };
        format!(
            r#"{{"op":"challenge","identity":{{"kind":"{kind}","name":"{}"}}}}"#,
            identity.name
        )
    }

    fn issued_credential(
        broker: &mut Broker,
        identity: &Identity,
        key: &SigningKey,
    ) -> ([u8; 32], i64) {
        let challenge = broker.challenge(identity).unwrap();
        let signature = key.sign(&challenge_message(&challenge)).to_bytes();
        let issued = broker.authenticate(&challenge, &signature).unwrap();
        (*issued.credential.as_bytes(), issued.expires_at)
    }

    #[test]
    fn simulated_ale_wire_challenge_authenticate_authorize_and_replay() {
        let (_dir, mut broker, identity, key) = test_broker();
        let challenge = match response(&mut broker, &challenge_wire(&identity)) {
            Response::Challenge {
                identity: wire_identity,
                nonce,
                expires_at,
            } => {
                assert_eq!(wire_identity.name, identity.name);
                assert!(expires_at > 0);
                (nonce, expires_at)
            }
            _ => panic!("expected challenge"),
        };
        let nonce = decode_hex::<32>(&challenge.0).unwrap();
        let proof = Challenge {
            identity: identity.clone(),
            nonce,
            expires_at: challenge.1,
        };
        assert!(challenge.1 <= current_time().unwrap() + CHALLENGE_LIFETIME);
        let signature = key.sign(&challenge_message(&proof)).to_bytes();
        let auth = format!(
            r#"{{"op":"authenticate","identity":{{"kind":"agent","name":"{}"}},"nonce":"{}","expires_at":{},"signature":"{}"}}"#,
            identity.name,
            challenge.0,
            challenge.1,
            hex::encode(signature)
        );
        let (credential, expires_at) = match response(&mut broker, &auth) {
            Response::Issued {
                credential,
                expires_at,
            } => (decode_hex::<32>(&credential.0).unwrap(), expires_at),
            _ => panic!("expected issued credential"),
        };
        assert!(expires_at > current_time().unwrap());

        let request = canonical_request("ale", "read_status", b"context", b"payload");
        let request_nonce = [71; 32];
        let credential = Credential::from_bytes(credential);
        let signature = key
            .sign(&request_message(&credential, &request_nonce, &request))
            .to_bytes();
        let authorize = format!(
            r#"{{"op":"authorize","credential":"{}","nonce":"{}","request":"{}","signature":"{}"}}"#,
            hex::encode(credential.as_bytes()),
            hex::encode(request_nonce),
            hex::encode(&request),
            hex::encode(signature)
        );
        match response(&mut broker, &authorize) {
            Response::Authorized {
                identity: authorized,
                replacement: None,
            } => assert_eq!(authorized.name, identity.name),
            _ => panic!("expected authorization"),
        }
        assert!(matches!(
            response(&mut broker, &authorize),
            Response::Rejected
        ));
    }

    #[test]
    fn revoke_wire_is_authenticated_atomic_and_not_admin() {
        let (_dir, mut broker, identity, key) = test_broker();
        let (credential_bytes, _) = issued_credential(&mut broker, &identity, &key);
        let credential = Credential::from_bytes(credential_bytes);
        let nonce = [19; 32];
        let request = canonical_request("zinga", "revoke_credential", &[], &[]);
        let signature = key
            .sign(&request_message(&credential, &nonce, &request))
            .to_bytes();
        let revoke = format!(
            r#"{{"op":"revoke","credential":"{}","nonce":"{}","signature":"{}"}}"#,
            hex::encode(credential.as_bytes()),
            hex::encode(nonce),
            hex::encode(signature)
        );
        assert!(matches!(response(&mut broker, &revoke), Response::Revoked));
        assert!(matches!(response(&mut broker, &revoke), Response::Rejected));
        let operation = canonical_request("ale", "read_status", b"", b"");
        let next_nonce = [20; 32];
        let signature = key
            .sign(&request_message(&credential, &next_nonce, &operation))
            .to_bytes();
        assert!(matches!(
            broker.authorize_request(&credential, next_nonce, &operation, &signature),
            Err(BrokerError::Rejected)
        ));

        let administrative =
            frame(r#"{"op":"revoke_identity","identity":{"kind":"agent","name":"ale_test"}}"#);
        assert!(matches!(
            response_frame(&mut broker, &administrative, None)
                .map(|wire| serde_json::from_slice::<Response>(&wire).unwrap()),
            Ok(Response::Rejected)
        ));
        let enrollment = frame(
            r#"{"op":"register","identity":{"kind":"agent","name":"new"},"public_key":"00"}"#,
        );
        assert!(matches!(
            response_frame(&mut broker, &enrollment, None)
                .map(|wire| serde_json::from_slice::<Response>(&wire).unwrap()),
            Ok(Response::Rejected)
        ));
    }

    #[test]
    fn aaa_lab_permit_wire_rejects_wrong_scope_and_replay() {
        let (dir, mut broker, _identity, _key) = test_broker();
        let zinga_key = SigningKey::from_bytes(&[44; 32]);
        let ale_key = SigningKey::from_bytes(&[45; 32]);
        let ale = Identity::new(Kind::Node, "ale").unwrap();
        broker
            .register(&ale, ale_key.verifying_key().to_bytes())
            .unwrap();

        let challenge = broker.challenge(&ale).unwrap();
        let signature = ale_key.sign(&challenge_message(&challenge)).to_bytes();
        let issued = broker.authenticate(&challenge, &signature).unwrap();
        let credential = Credential::from_bytes(*issued.credential.as_bytes());
        let payload = br#"{"check":"python"}"#;
        let request_nonce = [71; 32];
        let request = canonical_request("aaa", "execute_aaa_check", b"aaa-python", payload);
        let signature = ale_key
            .sign(&request_message(&credential, &request_nonce, &request))
            .to_bytes();

        let authorized = broker
            .authorize_aaa_lab_permit(
                &credential,
                request_nonce,
                "aaa-python",
                "python",
                payload,
                &signature,
                &zinga_key,
            )
            .unwrap();
        assert_eq!(authorized.identity.name, "ale");
        assert_eq!(authorized.permit.recipient, "aaa");
        assert_eq!(authorized.permit.specialist, "aaa-python");
        assert!(identity_broker::aaa_lab_permit::verify_permit(
            &authorized.permit,
            &zinga_key.verifying_key(),
            current_time().unwrap(),
            payload,
        ));

        assert!(broker
            .authorize_aaa_lab_permit(
                &credential,
                request_nonce,
                "aaa-python",
                "python",
                payload,
                &signature,
                &zinga_key,
            )
            .is_err());

        let replay_nonce = [72; 32];
        let replay_request = canonical_request("aaa", "execute_aaa_check", b"aaa-python", payload);
        let replay_signature = ale_key
            .sign(&request_message(
                &credential,
                &replay_nonce,
                &replay_request,
            ))
            .to_bytes();
        assert!(broker
            .authorize_aaa_lab_permit(
                &credential,
                replay_nonce,
                "aaa-python",
                "python",
                payload,
                &replay_signature,
                &zinga_key,
            )
            .is_ok());

        let wrong_request_nonce = [73; 32];
        let wrong_request = canonical_request("aaa", "execute_aaa_check", b"aaa-ragno", payload);
        let wrong_signature = ale_key
            .sign(&request_message(
                &credential,
                &wrong_request_nonce,
                &wrong_request,
            ))
            .to_bytes();
        assert!(broker
            .authorize_aaa_lab_permit(
                &credential,
                wrong_request_nonce,
                "aaa-ragno",
                "python",
                payload,
                &wrong_signature,
                &zinga_key,
            )
            .is_err());
        drop(dir);
    }

    #[test]
    fn frames_hex_canonical_requests_and_schemas_are_bounded() {
        let (_dir, mut broker, _identity, _key) = test_broker();
        assert!(matches!(
            dispatch(&mut broker, &vec![b' '; MAX_FRAME + 1], None),
            Err(DispatchError::Rejected)
        ));
        assert!(matches!(
            dispatch(
                &mut broker,
                &frame(
                    r#"{"op":"challenge","identity":{"kind":"agent","name":"ale_test"},"admin":true}"#
                ),
                None
            ),
            Err(DispatchError::Rejected)
        ));
        assert!(matches!(
            response(
                &mut broker,
                r#"{"op":"authenticate","identity":{"kind":"agent","name":"ale_test"},"nonce":"00","expires_at":1,"signature":"00"}"#
            ),
            Response::Rejected
        ));
        assert!(!valid_canonical_request(b"ale/request/v1\0"));
        assert!(valid_canonical_request(&canonical_request(
            "ale",
            "read",
            &[],
            &[]
        )));
        let mut trailing = canonical_request("ale", "read", &[], &[]);
        trailing.push(0);
        assert!(!valid_canonical_request(&trailing));
        assert!(!valid_canonical_request(&vec![0; MAX_REQUEST + 1]));
    }

    #[test]
    fn authorize_cannot_use_the_special_revoke_operation() {
        let (_dir, mut broker, identity, key) = test_broker();
        let (credential_bytes, _) = issued_credential(&mut broker, &identity, &key);
        let credential = Credential::from_bytes(credential_bytes);
        let request = canonical_request("zinga", "revoke_credential", &[], &[]);
        let nonce = [54; 32];
        let signature = key
            .sign(&request_message(&credential, &nonce, &request))
            .to_bytes();
        let authorize = format!(
            r#"{{"op":"authorize","credential":"{}","nonce":"{}","request":"{}","signature":"{}"}}"#,
            hex::encode(credential.as_bytes()),
            hex::encode(nonce),
            hex::encode(&request),
            hex::encode(signature)
        );
        assert!(matches!(
            response(&mut broker, &authorize),
            Response::Rejected
        ));
    }
}
