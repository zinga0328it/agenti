use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use ragno_swarm::{
    identity::{Client, Error as IdentityError, Transport},
    inventory::AGENTS,
    worker::{Worker, MAX_MESSAGE_BYTES},
    Adapter, Assignment, Error,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct State {
    key: VerifyingKey,
    expires: i64,
    credential: String,
    challenge_used: bool,
    nonces: HashSet<String>,
    expected: Option<Vec<u8>>,
    reject: bool,
    bad_identity: bool,
    lose_response: bool,
    rotate: bool,
    hang: bool,
    expired_challenge: bool,
    expired_credential: bool,
    malformed: bool,
    revocations: usize,
    reject_revoke: bool,
    revoked: bool,
}

#[derive(Clone)]
struct Broker(Arc<Mutex<State>>);

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn bytes<const N: usize>(v: &Value) -> [u8; N] {
    hex::decode(v.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

fn append(out: &mut Vec<u8>, v: &[u8]) {
    out.extend_from_slice(&(v.len() as u64).to_be_bytes());
    out.extend_from_slice(v);
}

fn expected_request(assignment: &Assignment) -> Vec<u8> {
    let mut out = b"ale/request/v1\0".to_vec();
    for field in [
        b"ragno".as_slice(),
        b"simulate_assignment",
        b"",
        &serde_json::to_vec(assignment).unwrap(),
    ] {
        append(&mut out, field);
    }
    out
}

impl Transport for Broker {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            if self.0.lock().unwrap().hang {
                std::future::pending::<()>().await;
            }
            let mut state = self.0.lock().unwrap();
            if state.malformed {
                return Ok(b"{not-json}\n".to_vec());
            }
            let request: Value = serde_json::from_slice(frame).unwrap();
            let identity = json!({"kind":"node", "name":"ragno"});
            let response = match request["op"].as_str().unwrap() {
                "challenge" => {
                    assert_eq!(request["identity"], identity);
                    state.challenge_used = false;
                    state.expires = if state.expired_challenge {
                        now() - 1
                    } else {
                        now() + 300
                    };
                    json!({"status":"challenge", "identity":identity, "nonce":hex::encode([1u8; 32]), "expires_at":state.expires})
                }
                "authenticate" => {
                    assert!(!state.challenge_used);
                    assert_eq!(request["identity"], identity);
                    assert_eq!(request["expires_at"], state.expires);
                    let mut msg = b"identity-broker/challenge/v1\0".to_vec();
                    append(&mut msg, b"node");
                    append(&mut msg, b"ragno");
                    msg.extend_from_slice(&bytes::<32>(&request["nonce"]));
                    msg.extend_from_slice(&state.expires.to_be_bytes());
                    state
                        .key
                        .verify_strict(&msg, &Signature::from_bytes(&bytes(&request["signature"])))
                        .unwrap();
                    state.challenge_used = true;
                    state.revoked = false;
                    let expires = if state.expired_credential {
                        now() - 1
                    } else {
                        now() + 43200
                    };
                    json!({"status":"issued", "credential":state.credential, "expires_at":expires})
                }
                "authorize" => {
                    assert!(!state.revoked);
                    assert_eq!(request["credential"], state.credential);
                    assert!(state
                        .nonces
                        .insert(request["nonce"].as_str().unwrap().to_owned()));
                    let payload = hex::decode(request["request"].as_str().unwrap()).unwrap();
                    assert_eq!(Some(&payload), state.expected.as_ref());
                    let mut msg = b"identity-broker/request/v1\0".to_vec();
                    msg.extend_from_slice(&Sha256::digest(bytes::<32>(&request["credential"])));
                    msg.extend_from_slice(&bytes::<32>(&request["nonce"]));
                    msg.extend_from_slice(&Sha256::digest(&payload));
                    state
                        .key
                        .verify_strict(&msg, &Signature::from_bytes(&bytes(&request["signature"])))
                        .unwrap();
                    if state.lose_response {
                        state.lose_response = false;
                        return Err(IdentityError::Unavailable);
                    }
                    if state.reject {
                        json!({"status":"rejected"})
                    } else {
                        let identity = if state.bad_identity {
                            json!({"kind":"node", "name":"other"})
                        } else {
                            identity
                        };
                        let replacement = if state.rotate {
                            state.rotate = false;
                            state.credential = hex::encode([3u8; 32]);
                            json!({"credential":state.credential, "expires_at":now()+43200})
                        } else {
                            Value::Null
                        };
                        json!({"status":"authorized", "identity":identity, "replacement":replacement})
                    }
                }
                "revoke" => {
                    assert!(!state.revoked);
                    assert_eq!(request["credential"], state.credential);
                    assert!(state
                        .nonces
                        .insert(request["nonce"].as_str().unwrap().to_owned()));
                    let mut canonical = b"ale/request/v1\0".to_vec();
                    for field in [b"zinga".as_slice(), b"revoke_credential", b"", b""] {
                        append(&mut canonical, field);
                    }
                    let mut msg = b"identity-broker/request/v1\0".to_vec();
                    msg.extend_from_slice(&Sha256::digest(bytes::<32>(&request["credential"])));
                    msg.extend_from_slice(&bytes::<32>(&request["nonce"]));
                    msg.extend_from_slice(&Sha256::digest(&canonical));
                    state
                        .key
                        .verify_strict(&msg, &Signature::from_bytes(&bytes(&request["signature"])))
                        .unwrap();
                    if state.reject_revoke {
                        json!({"status":"rejected"})
                    } else {
                        state.revocations += 1;
                        state.revoked = true;
                        json!({"status":"revoked"})
                    }
                }
                _ => panic!("operazione inattesa"),
            };
            let mut data = serde_json::to_vec(&response).unwrap();
            data.push(b'\n');
            Ok(data)
        })
    }
}

fn setup() -> (Broker, Adapter<Broker>) {
    let key = SigningKey::from_bytes(&[9; 32]);
    let broker = Broker(Arc::new(Mutex::new(State {
        key: key.verifying_key(),
        expires: 0,
        credential: hex::encode([2u8; 32]),
        challenge_used: false,
        nonces: HashSet::new(),
        expected: None,
        reject: false,
        bad_identity: false,
        lose_response: false,
        rotate: false,
        hang: false,
        expired_challenge: false,
        expired_credential: false,
        malformed: false,
        revocations: 0,
        reject_revoke: false,
        revoked: false,
    })));
    let client = Client::new(broker.clone(), key, Duration::from_millis(100)).unwrap();
    (broker, Adapter::new(client))
}

#[tokio::test]
async fn worker_revokes_rotated_credential_and_rejects_duplicate() {
    let (broker, adapter) = setup();
    let task = assignment("worker-1");
    {
        let mut state = broker.0.lock().unwrap();
        state.expected = Some(expected_request(&task));
        state.rotate = true;
    }
    let mut worker = Worker::new(adapter);
    let frame = serde_json::to_vec(&task).unwrap();
    let report = worker.handle(&frame).await;
    assert_eq!(report.id.as_deref(), Some("worker-1"));
    assert_eq!(report.status, "simulated");
    assert_eq!(report.revocation, "revoked");
    assert_eq!(broker.0.lock().unwrap().revocations, 1);
    let duplicate = worker.handle(&frame).await;
    assert_eq!(duplicate.error, Some("duplicate"));
    assert_eq!(broker.0.lock().unwrap().revocations, 1);
}

#[tokio::test]
async fn worker_fails_closed_on_broker_errors_and_invalid_input() {
    let (broker, adapter) = setup();
    let mut worker = Worker::new(adapter);
    let task = assignment("worker-2");
    broker.0.lock().unwrap().expected = Some(expected_request(&task));
    broker.0.lock().unwrap().reject_revoke = true;
    let frame = serde_json::to_vec(&task).unwrap();
    let report = worker.handle(&frame).await;
    assert_eq!(report.error, Some("revocation_failed"));
    assert_eq!(report.revocation, "unknown");
    assert_eq!(worker.handle(&frame).await.error, Some("duplicate"));
    assert_eq!(
        worker
            .handle(&vec![b'a'; MAX_MESSAGE_BYTES + 1])
            .await
            .error,
        Some("message_too_large")
    );
    assert_eq!(
        worker
            .handle(br#"{"id":"x","agent":"apache2","description":"x","command":"sh"}"#)
            .await
            .error,
        Some("invalid_json")
    );
    let unknown = br#"{"id":"valid","agent":"unknown","description":"x"}"#;
    let report = worker.handle(unknown).await;
    assert_eq!(report.id.as_deref(), Some("valid"));
    assert_eq!(report.error, Some("unknown_agent"));
}

#[tokio::test]
async fn worker_reports_uncertain_authorization_and_never_retries() {
    let (broker, adapter) = setup();
    let mut worker = Worker::new(adapter);
    let task = assignment("worker-3");
    broker.0.lock().unwrap().expected = Some(expected_request(&task));
    broker.0.lock().unwrap().lose_response = true;
    let frame = serde_json::to_vec(&task).unwrap();
    let report = worker.handle(&frame).await;
    assert_eq!(report.error, Some("simulation_and_revocation_failed"));
    assert_eq!(report.revocation, "unknown");
    assert_eq!(worker.handle(&frame).await.error, Some("duplicate"));
    assert_eq!(broker.0.lock().unwrap().revocations, 0);
}

#[tokio::test]
async fn worker_revokes_after_explicit_authorization_rejection() {
    let (broker, adapter) = setup();
    let task = assignment("worker-rejected");
    {
        let mut state = broker.0.lock().unwrap();
        state.expected = Some(expected_request(&task));
        state.reject = true;
    }
    let mut worker = Worker::new(adapter);
    let frame = serde_json::to_vec(&task).unwrap();
    let report = worker.handle(&frame).await;
    assert_eq!(report.id.as_deref(), Some("worker-rejected"));
    assert_eq!(report.error, Some("simulation_failed"));
    assert_eq!(report.revocation, "revoked");
    assert_eq!(broker.0.lock().unwrap().revocations, 1);
    assert_eq!(worker.handle(&frame).await.error, Some("duplicate"));
}

fn assignment(id: &str) -> Assignment {
    Assignment {
        id: id.into(),
        agent: "apache2".into(),
        description: "Analisi simulata".into(),
    }
}

#[tokio::test]
async fn signed_simulation_rotation_and_duplicate() {
    let (broker, mut adapter) = setup();
    let first = assignment("one");
    broker.0.lock().unwrap().expected = Some(expected_request(&first));
    assert!(matches!(
        adapter.simulate(first.clone()).await,
        Err(Error::Identity(IdentityError::Rejected))
    ));
    adapter.authenticate().await.unwrap();
    broker.0.lock().unwrap().rotate = true;
    assert_eq!(
        adapter.simulate(first.clone()).await.unwrap().assignment,
        first
    );
    assert!(matches!(
        adapter.simulate(first.clone()).await,
        Err(Error::Duplicate)
    ));
    assert_eq!(adapter.result("one").unwrap().assignment, first);
    let second = assignment("two");
    broker.0.lock().unwrap().expected = Some(expected_request(&second));
    adapter.simulate(second).await.unwrap();
    assert_eq!(broker.0.lock().unwrap().nonces.len(), 2);
}

#[tokio::test]
async fn rejection_or_lost_response_invalidates_credential_and_never_records() {
    for mode in 0..3 {
        let (broker, mut adapter) = setup();
        let task = assignment("one");
        broker.0.lock().unwrap().expected = Some(expected_request(&task));
        adapter.authenticate().await.unwrap();
        {
            let mut s = broker.0.lock().unwrap();
            s.reject = mode == 0;
            s.bad_identity = mode == 1;
            s.lose_response = mode == 2;
        }
        assert!(adapter.simulate(task.clone()).await.is_err());
        assert!(adapter.result("one").is_none());
        assert!(matches!(
            adapter.simulate(task).await,
            Err(Error::Identity(IdentityError::Rejected))
        ));
        assert_eq!(broker.0.lock().unwrap().nonces.len(), 1);
    }
}

#[tokio::test]
async fn timeout_fails_closed_and_input_is_checked() {
    let (broker, mut adapter) = setup();
    assert_eq!(AGENTS.len(), 15);
    assert_eq!(
        AGENTS.iter().map(|a| a.name).collect::<HashSet<_>>().len(),
        15
    );
    let mut unknown = assignment("id");
    unknown.agent = "not-registered".into();
    assert!(matches!(
        adapter.simulate(unknown).await,
        Err(Error::UnknownAgent)
    ));
    assert!(matches!(
        adapter.simulate(assignment("bad id")).await,
        Err(Error::Invalid)
    ));
    broker.0.lock().unwrap().hang = true;
    assert!(matches!(
        adapter.authenticate().await,
        Err(Error::Identity(IdentityError::Timeout))
    ));
    assert!(matches!(
        adapter.simulate(assignment("id")).await,
        Err(Error::Identity(IdentityError::Rejected))
    ));
}

#[tokio::test]
async fn expired_and_malformed_authentication_fail_closed() {
    for mode in 0..3 {
        let (broker, mut adapter) = setup();
        {
            let mut s = broker.0.lock().unwrap();
            s.expired_challenge = mode == 0;
            s.expired_credential = mode == 1;
            s.malformed = mode == 2;
        }

        assert!(matches!(
            adapter.authenticate().await,
            Err(Error::Identity(IdentityError::Protocol))
        ));
        assert!(matches!(
            adapter.simulate(assignment("id")).await,
            Err(Error::Identity(IdentityError::Rejected))
        ));
        assert!(adapter.result("id").is_none());
    }
}

#[tokio::test]
async fn every_catalogued_agent_accepts_a_simulated_assignment() {
    let (broker, mut adapter) = setup();
    adapter.authenticate().await.unwrap();
    for (index, agent) in AGENTS.iter().enumerate() {
        let task = Assignment {
            id: format!("task-{index}"),
            agent: agent.name.into(),
            description: "Solo simulazione".into(),
        };
        broker.0.lock().unwrap().expected = Some(expected_request(&task));
        assert_eq!(
            adapter.simulate(task.clone()).await.unwrap().assignment,
            task
        );
    }
}
