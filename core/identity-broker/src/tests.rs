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

#[test]
fn concurrent_duplicate_aaa_lab_permits_have_one_winner() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("broker.sqlite");
    let mut broker = Broker::open(&db_path).unwrap();
    let ale = Identity::new(Kind::Node, "ale").unwrap();
    let ale_key = SigningKey::from_bytes(&[8; 32]);
    broker
        .register(&ale, ale_key.verifying_key().to_bytes())
        .unwrap();
    let issued = login(&mut broker, &ale, &ale_key, START);
    let credential_bytes = *issued.credential.as_bytes();
    let payload = br#"{"check":"python"}"#;
    let request_nonce = [71; 32];
    let request = canonical_request("aaa", "execute_aaa_check", b"aaa-python", payload);
    let signature = ale_key
        .sign(&request_message(
            &issued.credential,
            &request_nonce,
            &request,
        ))
        .to_bytes();
    let zinga_key = SigningKey::from_bytes(&[55; 32]);

    let barrier = Arc::new(Barrier::new(2));
    let mut joins = Vec::new();
    for _ in 0..2 {
        let db_path = db_path.clone();
        let barrier = barrier.clone();
        let zinga_key = zinga_key.clone();
        joins.push(std::thread::spawn(move || {
            barrier.wait();
            let mut broker = Broker::open_existing(db_path).unwrap();
            let credential = Credential::from_bytes(credential_bytes);
            broker
                .authorize_aaa_lab_permit_at(
                    &credential,
                    request_nonce,
                    "aaa-python",
                    "python",
                    payload,
                    &signature,
                    &zinga_key,
                    START,
                )
                .is_ok()
        }));
    }
    let winners: usize = joins
        .into_iter()
        .map(|join| usize::from(join.join().unwrap()))
        .sum();
    assert_eq!(winners, 1);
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
    let winners = results.iter().filter(|result| result.is_ok()).count();
    assert_eq!(winners, 1);
    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 7);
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
    let winners = results.iter().filter(|result| result.is_ok()).count();
    assert_eq!(winners, 1);
    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 7);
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

#[test]
fn global_limit_survives_reopen_blocks_and_recovers() {
    let (dir, mut broker, _, _) = setup();
    for _ in 0..GLOBAL_LIMIT {
        broker.admit_wire_at(START).unwrap();
    }
    drop(broker);
    let mut broker = Broker::open(dir.path().join("broker.sqlite")).unwrap();
    assert!(matches!(broker.admit_wire_at(START), Err(Error::Rejected)));
    assert!(matches!(
        broker.admit_wire_at(START + BLOCK_TIME - 1),
        Err(Error::Rejected)
    ));
    broker.admit_wire_at(START + BLOCK_TIME).unwrap();
    assert!(matches!(broker.admit_wire_at(START - 1), Err(Error::Clock)));
}

#[test]
fn trusted_node_limit_requires_fresh_valid_proof_and_is_persistent() {
    let (dir, mut broker, _, _) = setup();
    let node = Identity::new(Kind::Node, "node").unwrap();
    let key = SigningKey::from_bytes(&[44; 32]);
    let attacker = SigningKey::from_bytes(&[45; 32]);
    broker
        .register(&node, key.verifying_key().to_bytes())
        .unwrap();
    let issued = login(&mut broker, &node, &key, START);
    let cred = &issued.credential;
    for i in 0..40 {
        let nonce = [i; 32];
        let sig = attacker
            .sign(&request_message(cred, &nonce, b"x"))
            .to_bytes();
        assert!(matches!(
            broker.authorize_at(cred, nonce, b"x", &sig, START),
            Err(Error::Rejected)
        ));
    }
    for i in 0..(NODE_LIMIT - 1) {
        request(&mut broker, cred, &key, [i as u8; 32], b"x", START).unwrap();
    }
    assert!(matches!(
        request(&mut broker, cred, &key, [0; 32], b"x", START),
        Err(Error::Rejected)
    ));
    let blocked: i64 = broker
        .db
        .query_row(
            "SELECT blocked_until FROM rate_limits WHERE scope='node:node'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blocked, 0);
    drop(broker);
    let mut broker = Broker::open(dir.path().join("broker.sqlite")).unwrap();
    assert!(matches!(
        request(&mut broker, cred, &key, [100; 32], b"x", START),
        Err(Error::Rejected)
    ));
    assert!(matches!(
        request(
            &mut broker,
            cred,
            &key,
            [101; 32],
            b"x",
            START + BLOCK_TIME - 1
        ),
        Err(Error::Rejected)
    ));
    request(&mut broker, cred, &key, [102; 32], b"x", START + BLOCK_TIME).unwrap();
}

#[test]
fn spoofed_challenges_do_not_limit_a_trusted_node() {
    let (_dir, mut broker, _, _) = setup();
    let node = Identity::new(Kind::Node, "node").unwrap();
    let key = SigningKey::from_bytes(&[46; 32]);
    broker
        .register(&node, key.verifying_key().to_bytes())
        .unwrap();
    for _ in 0..NODE_LIMIT + 1 {
        broker.challenge_at(&node, START).unwrap();
    }
    let rows: i64 = broker
        .db
        .query_row(
            "SELECT count(*) FROM rate_limits WHERE scope='node:node'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
    login(&mut broker, &node, &key, START);
}

#[test]
fn concurrent_global_admission_never_exceeds_limit() {
    let (dir, mut broker, _, _) = setup();
    for _ in 0..GLOBAL_LIMIT - 10 {
        broker.admit_wire_at(START).unwrap();
    }
    drop(broker);
    let path = dir.path().join("broker.sqlite");
    let barrier = Arc::new(Barrier::new(24));
    let handles: Vec<_> = (0..24)
        .map(|_| {
            let mut broker = Broker::open(&path).unwrap();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                broker.admit_wire_at(START)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let accepted = results.iter().filter(|result| result.is_ok()).count() as i64;
    assert!(accepted > 0);
    assert!(accepted <= 10);
    assert_eq!(
        results.iter().filter(|result| result.is_err()).count(),
        24 - accepted as usize
    );
    let broker = Broker::open(path).unwrap();
    let count: i64 = broker
        .db
        .query_row(
            "SELECT count FROM rate_limits WHERE scope='global'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, GLOBAL_LIMIT - 10 + accepted);
    assert!(count <= GLOBAL_LIMIT);
}

#[test]
fn cleanup_retains_live_replay_state_and_audit_is_bounded() {
    let (_dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    request(&mut broker, &issued.credential, &key, [7; 32], b"x", START).unwrap();
    let expired = broker.challenge_at(&identity, START).unwrap();
    broker.admit_wire_at(START + CHALLENGE_LIFETIME).unwrap();
    assert!(matches!(
        request(
            &mut broker,
            &issued.credential,
            &key,
            [7; 32],
            b"x",
            START + CHALLENGE_LIFETIME
        ),
        Err(Error::Rejected)
    ));
    let count: i64 = broker
        .db
        .query_row(
            "SELECT count(*) FROM challenges WHERE nonce=?1",
            [expired.nonce.as_slice()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    let tx = broker.db.transaction().unwrap();
    for _ in 0..AUDIT_LIMIT + 50 {
        audit(&tx, START, "request_rejected", None).unwrap();
    }
    tx.commit().unwrap();
    let count: i64 = broker
        .db
        .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, AUDIT_LIMIT);
    broker.admit_wire_at(START + LIFETIME).unwrap();
    let count: i64 = broker
        .db
        .query_row("SELECT count(*) FROM used_nonces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn admission_errors_fail_closed() {
    let (_dir, mut broker, _, _) = setup();
    broker.db.execute_batch("DROP TABLE rate_limits").unwrap();
    assert!(matches!(
        broker.admit_wire_at(START),
        Err(Error::Database(_))
    ));
}

#[test]
fn sqlite_full_denies_admission() {
    let (_dir, mut broker, _, _) = setup();
    broker
        .db
        .execute_batch(
            "CREATE TABLE pressure(data BLOB);
         CREATE TRIGGER pressure_on_admission BEFORE INSERT ON rate_limits
         BEGIN INSERT INTO pressure VALUES (zeroblob(1048576)); END;",
        )
        .unwrap();
    let pages: i64 = broker
        .db
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    broker
        .db
        .query_row(&format!("PRAGMA max_page_count={pages}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
    assert!(matches!(
        broker.admit_wire_at(START),
        Err(Error::Database(_))
    ));
    let count: i64 = broker
        .db
        .query_row("SELECT count(*) FROM rate_limits", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn authorization_error_rolls_back() {
    let (_dir, mut broker, identity, key) = setup();
    let issued = login(&mut broker, &identity, &key, START);
    let time = issued.expires_at - ROTATE_BEFORE;
    let nonce = [99; 32];

    broker
        .db
        .execute_batch(
            "CREATE TRIGGER fail_authorization
         BEFORE INSERT ON audit
         WHEN NEW.event='request_authorized'
         BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
        )
        .unwrap();

    assert!(matches!(
        request(&mut broker, &issued.credential, &key, nonce, b"test", time),
        Err(Error::Database(_))
    ));

    let count: i64 = broker
        .db
        .query_row("SELECT count(*) FROM credentials", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);

    broker
        .db
        .execute_batch("DROP TRIGGER fail_authorization")
        .unwrap();

    let result = request(&mut broker, &issued.credential, &key, nonce, b"test", time).unwrap();

    assert!(result.replacement.is_some());
}
