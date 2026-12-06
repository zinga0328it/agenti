use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use swarm::zinga::{canonical_request, Client, Error, Identity, Kind, SshTransport, Transport};

struct State {
    key: VerifyingKey,
    identity: Identity,
    challenge: Option<(String, i64)>,
    credential: Option<String>,
    used: HashSet<String>,
    rotate: bool,
    lose_response: bool,
    hang: bool,
    expired: bool,
    last_request: Vec<u8>,
}

#[derive(Clone)]
struct Mock(Arc<Mutex<State>>);

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn append(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u64).to_be_bytes());
    out.extend_from_slice(value);
}

fn bytes<const N: usize>(value: &Value) -> [u8; N] {
    hex::decode(value.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

impl Transport for Mock {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>> {
        Box::pin(async move {
            if self.0.lock().unwrap().hang {
                std::future::pending::<()>().await;
            }
            let mut s = self.0.lock().unwrap();
            let v: Value = serde_json::from_slice(frame).unwrap();
            let response = match v["op"].as_str().unwrap() {
                "challenge" => {
                    let nonce = hex::encode([1; 32]);
                    let expires_at = now() + 300;
                    s.challenge = Some((nonce.clone(), expires_at));
                    json!({"status":"challenge","identity":s.identity,"nonce":nonce,"expires_at":expires_at})
                }
                "authenticate" => {
                    let nonce: [u8; 32] = bytes(&v["nonce"]);
                    let expires_at = v["expires_at"].as_i64().unwrap();
                    let mut msg = b"identity-broker/challenge/v1\0".to_vec();
                    append(&mut msg, b"node");
                    append(&mut msg, s.identity.name.as_bytes());
                    msg.extend_from_slice(&nonce);
                    msg.extend_from_slice(&expires_at.to_be_bytes());
                    let sig = Signature::from_bytes(&bytes(&v["signature"]));
                    if s.challenge.take()
                        != Some((v["nonce"].as_str().unwrap().to_owned(), expires_at))
                        || v["identity"] != serde_json::to_value(&s.identity).unwrap()
                        || s.key.verify_strict(&msg, &sig).is_err()
                    {
                        json!({"status":"rejected"})
                    } else {
                        let credential = hex::encode([2; 32]);
                        s.credential = Some(credential.clone());
                        s.used.clear();
                        let expires_at = if s.expired { now() - 1 } else { now() + 43200 };
                        json!({"status":"issued","credential":credential,"expires_at":expires_at})
                    }
                }
                "authorize" => {
                    s.last_request = frame.to_vec();
                    let secret: [u8; 32] = bytes(&v["credential"]);
                    let nonce: [u8; 32] = bytes(&v["nonce"]);
                    let request = hex::decode(v["request"].as_str().unwrap()).unwrap();
                    let mut msg = b"identity-broker/request/v1\0".to_vec();
                    msg.extend_from_slice(&Sha256::digest(secret));
                    msg.extend_from_slice(&nonce);
                    msg.extend_from_slice(&Sha256::digest(request));
                    let sig = Signature::from_bytes(&bytes(&v["signature"]));
                    let nonce_hex = v["nonce"].as_str().unwrap().to_owned();
                    if s.credential.as_deref() != v["credential"].as_str()
                        || s.key.verify_strict(&msg, &sig).is_err()
                        || !s.used.insert(nonce_hex)
                    {
                        json!({"status":"rejected"})
                    } else {
                        let replacement = if s.rotate {
                            s.rotate = false;
                            let next = hex::encode([3; 32]);
                            s.credential = Some(next.clone());
                            s.used.clear();
                            Some(json!({"credential":next,"expires_at":now()+43200}))
                        } else {
                            None
                        };
                        json!({"status":"authorized","identity":s.identity,"replacement":replacement})
                    }
                }
                "revoke" => {
                    let secret: [u8; 32] = bytes(&v["credential"]);
                    let nonce: [u8; 32] = bytes(&v["nonce"]);
                    let request =
                        canonical_request("zinga", "revoke_credential", b"", b"").unwrap();
                    let mut msg = b"identity-broker/request/v1\0".to_vec();
                    msg.extend_from_slice(&Sha256::digest(secret));
                    msg.extend_from_slice(&nonce);
                    msg.extend_from_slice(&Sha256::digest(request));
                    let sig = Signature::from_bytes(&bytes(&v["signature"]));
                    let nonce_hex = v["nonce"].as_str().unwrap().to_owned();
                    if s.credential.as_deref() != v["credential"].as_str()
                        || s.key.verify_strict(&msg, &sig).is_err()
                        || !s.used.insert(nonce_hex)
                    {
                        json!({"status":"rejected"})
                    } else {
                        s.credential = None;
                        json!({"status":"revoked"})
                    }
                }
                _ => panic!("unexpected operation"),
            };
            if s.lose_response {
                s.lose_response = false;
                return Err(Error::Unavailable);
            }
            let mut result = serde_json::to_vec(&response).unwrap();
            result.push(b'\n');
            Ok(result)
        })
    }
}

fn setup() -> (Mock, Client<Mock>) {
    let key = SigningKey::from_bytes(&[9; 32]);
    let identity = Identity {
        kind: Kind::Node,
        name: "ale".into(),
    };
    let mock = Mock(Arc::new(Mutex::new(State {
        key: key.verifying_key(),
        identity: identity.clone(),
        challenge: None,
        credential: None,
        used: HashSet::new(),
        rotate: false,
        lose_response: false,
        hang: false,
        expired: false,
        last_request: Vec::new(),
    })));
    let client = Client::new(mock.clone(), identity, key)
        .unwrap()
        .with_timeout(Duration::from_millis(50))
        .unwrap();
    (mock, client)
}

#[tokio::test]
async fn authentication_rotation_replay_and_revocation() {
    let (mock, mut client) = setup();
    let request = canonical_request("zinga", "read", b"ctx", b"payload").unwrap();
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    client.authenticate().await.unwrap();
    client.authorize(&request).await.unwrap();
    let replay = mock.0.lock().unwrap().last_request.clone();
    let result: Value = serde_json::from_slice(&mock.exchange(&replay).await.unwrap()).unwrap();
    assert_eq!(result["status"], "rejected");
    let mut tampered: Value = serde_json::from_slice(&replay).unwrap();
    tampered["request"] = json!(hex::encode(b"different"));
    tampered["nonce"] = json!(hex::encode([42; 32]));
    let result: Value = serde_json::from_slice(
        &mock
            .exchange(&serde_json::to_vec(&tampered).unwrap())
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(result["status"], "rejected");
    let reserved = canonical_request("zinga", "revoke_credential", b"", b"").unwrap();
    assert!(matches!(
        client.authorize(&reserved).await,
        Err(Error::Invalid)
    ));
    mock.0.lock().unwrap().rotate = true;
    client.authorize(&request).await.unwrap();
    client.authorize(&request).await.unwrap();
    mock.0.lock().unwrap().credential = None;
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
}

#[tokio::test]
async fn lost_rotation_and_timeout_fail_closed_until_reauthentication() {
    let (mock, mut client) = setup();
    let request = canonical_request("zinga", "read", b"", b"x").unwrap();
    client.authenticate().await.unwrap();
    {
        let mut state = mock.0.lock().unwrap();
        state.rotate = true;
        state.lose_response = true;
    }
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Unavailable)
    ));
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    client.authenticate().await.unwrap();
    mock.0.lock().unwrap().hang = true;
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Timeout)
    ));
    mock.0.lock().unwrap().hang = false;
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    client.authenticate().await.unwrap();
    client.authorize(&request).await.unwrap();
    client.revoke().await.unwrap();
    assert!(mock.0.lock().unwrap().credential.is_none());
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    client.authenticate().await.unwrap();
    client.forget();
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
}

#[tokio::test]
async fn expired_credentials_and_lost_revocation_response_fail_closed() {
    let (mock, mut client) = setup();
    let request = canonical_request("zinga", "read", b"", b"x").unwrap();
    mock.0.lock().unwrap().expired = true;
    assert!(matches!(client.authenticate().await, Err(Error::Protocol)));
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
    mock.0.lock().unwrap().expired = false;
    client.authenticate().await.unwrap();
    mock.0.lock().unwrap().lose_response = true;
    assert!(matches!(client.revoke().await, Err(Error::Unavailable)));
    assert!(mock.0.lock().unwrap().credential.is_none());
    assert!(matches!(
        client.authorize(&request).await,
        Err(Error::Rejected)
    ));
}

#[tokio::test]
async fn ssh_configuration_rejects_non_yggdrasil_before_connecting() {
    let ssh = SshTransport {
        host: "::1".parse().unwrap(),
        port: 22,
        user: "ale".into(),
        identity_file: "/not-used".into(),
        known_hosts: "/not-used".into(),
        timeout: Duration::from_secs(1),
    };
    assert!(matches!(ssh.exchange(b"{}\n").await, Err(Error::Invalid)));
    assert!(canonical_request("", "read", b"", b"").is_err());
}
