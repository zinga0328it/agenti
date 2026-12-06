use super::*;
use ed25519_dalek::{Signer, SigningKey};
use std::sync::{Arc, Barrier};
use tempfile::tempdir;

const START: i64 = 1_800_000_000;

fn setup() -> (tempfile::TempDir, Broker, Identity, SigningKey) {
    let dir = tempdir().unwrap();
    let mut broker = Broker::open(dir.path().join("broker.sqlite")).unwrap();
    let identity = Identity::new(Kind::Agent, "agent_1").unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    broker
        .register(&identity, key.verifying_key().to_bytes())
        .unwrap();
    (dir, broker, identity, key)
}

fn login(
    broker: &mut Broker,
    identity: &Identity,
    key: &SigningKey,
    time: i64,
) -> IssuedCredential {
    let challenge = broker.challenge_at(identity, time).unwrap();
    let signature = key.sign(&challenge_message(&challenge)).to_bytes();
    broker
        .authenticate_at(&challenge, &signature, time)
        .unwrap()
}

fn request(
    broker: &mut Broker,
    credential: &Credential,
    key: &SigningKey,
    nonce: [u8; 32],
    payload: &[u8],
    time: i64,
) -> Result<Authorization, Error> {
    let signature = key
        .sign(&request_message(credential, &nonce, payload))
        .to_bytes();
    broker.authorize_at(credential, nonce, payload, &signature, time)
}

#[test]
fn identity_challenge_signature_and_replay_are_checked() {
    let (_dir, mut broker, agent, key) = setup();
    let node = Identity::new(Kind::Node, "node_1").unwrap();
    let node_key = SigningKey::from_bytes(&[8; 32]);
    broker
        .register(&node, node_key.verifying_key().to_bytes())
        .unwrap();
    assert!(matches!(
        Identity::new(Kind::Node, "../bad"),
        Err(Error::InvalidIdentity)
    ));
    let challenge = broker.challenge_at(&agent, START).unwrap();
    let wrong = node_key.sign(&challenge_message(&challenge)).to_bytes();
    assert!(matches!(
        broker.authenticate_at(&challenge, &wrong, START),
        Err(Error::Rejected)
    ));
    let mut altered = challenge.clone();
    altered.identity = node.clone();
    let signed = key.sign(&challenge_message(&challenge)).to_bytes();
    assert!(matches!(
        broker.authenticate_at(&altered, &signed, START),
        Err(Error::Rejected)
    ));
    let credential = broker.authenticate_at(&challenge, &signed, START).unwrap();
    assert_eq!(credential.expires_at, START + LIFETIME);
    assert!(matches!(
        broker.authenticate_at(&challenge, &signed, START),
        Err(Error::Rejected)
    ));
    let expired = broker.challenge_at(&node, START).unwrap();
    let signature = node_key.sign(&challenge_message(&expired)).to_bytes();
    assert!(matches!(
        broker.authenticate_at(&expired, &signature, START + CHALLENGE_LIFETIME),
        Err(Error::Rejected)
    ));
}

#[test]
fn request_binding_replay_revocation_and_rotation() {
    let (_dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    let cred = &issued.credential;
    let sig = key
        .sign(&request_message(cred, &[1; 32], b"read"))
        .to_bytes();
    let attacker = SigningKey::from_bytes(&[10; 32]);
    let forged = attacker
        .sign(&request_message(cred, &[1; 32], b"read"))
        .to_bytes();
    assert!(matches!(
        broker.authorize_at(cred, [1; 32], b"read", &forged, START),
        Err(Error::Rejected)
    ));
    let fake = Credential::from_bytes([11; 32]);
    assert!(matches!(
        request(&mut broker, &fake, &key, [8; 32], b"read", START),
        Err(Error::Rejected)
    ));
    assert!(matches!(
        broker.authorize_at(cred, [1; 32], b"write", &sig, START),
        Err(Error::Rejected)
    ));
    assert_eq!(
        broker
            .authorize_at(cred, [1; 32], b"read", &sig, START)
            .unwrap()
            .identity,
        identity
    );
    assert!(matches!(
        broker.authorize_at(cred, [1; 32], b"read", &sig, START),
        Err(Error::Rejected)
    ));
    let rotated = request(
        &mut broker,
        cred,
        &key,
        [2; 32],
        b"read",
        START + LIFETIME - ROTATE_BEFORE,
    )
    .unwrap()
    .replacement
    .unwrap();
    assert_eq!(
        rotated.expires_at,
        START + LIFETIME - ROTATE_BEFORE + LIFETIME
    );
    assert!(matches!(
        request(
            &mut broker,
            cred,
            &key,
            [3; 32],
            b"read",
            START + LIFETIME - ROTATE_BEFORE
        ),
        Err(Error::Rejected)
    ));
    request(
        &mut broker,
        &rotated.credential,
        &key,
        [3; 32],
        b"read",
        START + LIFETIME - ROTATE_BEFORE,
    )
    .unwrap();
    broker.revoke_credential(&rotated.credential).unwrap();
    assert!(matches!(
        request(
            &mut broker,
            &rotated.credential,
            &key,
            [4; 32],
            b"read",
            START + LIFETIME - ROTATE_BEFORE
        ),
        Err(Error::Rejected)
    ));
}

#[test]
fn authenticated_revocation_is_atomic_with_nonce_consumption_and_rotation() {
    let (_dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    let credential = &issued.credential;
    let nonce = [41; 32];
    let request = canonical_request("zinga", "revoke_credential", &[], &[]);
    let signature = key
        .sign(&request_message(credential, &nonce, &request))
        .to_bytes();
    let time = issued.expires_at - ROTATE_BEFORE;

    assert_eq!(
        broker
            .revoke_authenticated_credential_at(credential, nonce, &signature, time)
            .unwrap(),
        identity
    );
    assert!(matches!(
        broker.revoke_authenticated_credential_at(credential, nonce, &signature, time),
        Err(Error::Rejected)
    ));
    let active: i64 = broker
        .db
        .query_row(
            "SELECT count(*) FROM credentials WHERE revoked=0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(active, 0);
    let consumed: i64 = broker
        .db
        .query_row(
            "SELECT count(*) FROM used_nonces WHERE digest=?1 AND nonce=?2",
            params![
                Sha256::digest(credential.as_bytes()).as_slice(),
                nonce.as_slice()
            ],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(consumed, 1);
}

#[test]
fn expiration_and_identity_revocation_fail_closed() {
    let (_dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    assert!(matches!(
        request(
            &mut broker,
            &issued.credential,
            &key,
            [1; 32],
            b"x",
            START + LIFETIME
        ),
        Err(Error::Rejected)
    ));
    let issued = login(&mut broker, &identity, &key, START);
    let pending = broker.challenge_at(&identity, START).unwrap();
    broker.revoke_identity(&identity).unwrap();
    let signature = key.sign(&challenge_message(&pending)).to_bytes();
    assert!(matches!(
        broker.authenticate_at(&pending, &signature, START),
        Err(Error::Rejected)
    ));
    assert!(matches!(
        broker.challenge_at(&identity, START),
        Err(Error::Rejected)
    ));
    assert!(matches!(
        request(&mut broker, &issued.credential, &key, [2; 32], b"x", START),
        Err(Error::Rejected)
    ));
}

#[test]
fn state_persists_and_audit_contains_no_secrets() {
    let (dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    let nonce = [9; 32];
    request(
        &mut broker,
        &issued.credential,
        &key,
        nonce,
        b"private-request",
        START,
    )
    .unwrap();
    drop(broker);
    let mut reopened = Broker::open(dir.path().join("broker.sqlite")).unwrap();
    assert!(matches!(
        request(
            &mut reopened,
            &issued.credential,
            &key,
            nonce,
            b"private-request",
            START
        ),
        Err(Error::Rejected)
    ));
    let events: String = {
        let mut stmt = reopened
            .db
            .prepare("SELECT event || coalesce(kind,'') || coalesce(name,'') FROM audit")
            .unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
        rows.map(|row| row.unwrap()).collect()
    };
    assert!(!events.contains("private-request"));
    let stored: i64 = reopened
        .db
        .query_row(
            "SELECT count(*) FROM credentials WHERE digest=?1",
            params![issued.credential.as_bytes().as_slice()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 0);
    assert_eq!(format!("{:?}", issued.credential), "Credential([REDACTED])");
}

#[test]
fn concurrent_duplicate_requests_have_one_winner() {
    let (dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    let path = dir.path().join("broker.sqlite");
    let bytes = *issued.credential.as_bytes();
    let signature = key
        .sign(&request_message(&issued.credential, &[4; 32], b"operation"))
        .to_bytes();
    drop(broker);
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut broker = Broker::open(path).unwrap();
                barrier.wait();
                broker
                    .authorize_at(
                        &Credential::from_bytes(bytes),
                        [4; 32],
                        b"operation",
                        &signature,
                        START,
                    )
                    .map(|_| ())
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Rejected)))
            .count(),
        7
    );
}

#[test]
fn concurrent_challenge_consumption_has_one_winner() {
    let (dir, mut broker, identity, key) = setup();
    let challenge = broker.challenge_at(&identity, START).unwrap();
    let signature = key.sign(&challenge_message(&challenge)).to_bytes();
    let path = dir.path().join("broker.sqlite");
    drop(broker);
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            let challenge = challenge.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut broker = Broker::open(path).unwrap();
                barrier.wait();
                broker
                    .authenticate_at(&challenge, &signature, START)
                    .map(|_| ())
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Rejected)))
            .count(),
        7
    );
}

#[test]
fn public_ale_interface_and_rotation_race() {
    let (dir, mut broker, identity, key) = setup();
    let challenge = broker.challenge(&identity).unwrap();
    let signature = key.sign(&challenge_message(&challenge)).to_bytes();
    let issued = broker.authenticate(&challenge, &signature).unwrap();
    let signature = key
        .sign(&request_message(
            &issued.credential,
            &[1; 32],
            b"ale-operation",
        ))
        .to_bytes();
    let result = broker
        .authorize_request(&issued.credential, [1; 32], b"ale-operation", &signature)
        .unwrap();
    assert_eq!(result.identity, identity);
    assert!(result.replacement.is_none());

    let time = issued.expires_at - ROTATE_BEFORE;
    let path = dir.path().join("broker.sqlite");
    let bytes = *issued.credential.as_bytes();
    drop(broker);
    let barrier = Arc::new(Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let path = path.clone();
            let barrier = barrier.clone();
            let key = key.clone();
            std::thread::spawn(move || {
                let mut broker = Broker::open(path).unwrap();
                let credential = Credential::from_bytes(bytes);
                let nonce = [i + 2; 32];
                let signature = key
                    .sign(&request_message(&credential, &nonce, b"operation"))
                    .to_bytes();
                barrier.wait();
                broker.authorize_at(&credential, nonce, b"operation", &signature, time)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_ok_and(|a| a.replacement.is_some()))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Rejected)))
            .count(),
        3
    );
}
