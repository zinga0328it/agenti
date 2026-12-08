use ed25519_dalek::{Signer, SigningKey};
use identity_broker::{challenge_message, request_message, Broker, Error, Identity, Kind};
use rusqlite::Connection;
use std::{path::Path, process::Command};
use tempfile::tempdir;

const KEY: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
const OTHER_KEY: &str = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";

fn command(db: &Path, kind: &str, name: &str, key: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zinga-identity-enroll"));
    command.arg(db).args([kind, name, key]);
    command
}

#[test]
fn registers_both_kinds_and_never_overwrites_even_after_revocation() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    assert!(command(&db, "node", "same", KEY)
        .output()
        .unwrap()
        .status
        .success());
    assert!(command(&db, "agent", "same", OTHER_KEY)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!command(&db, "node", "same", OTHER_KEY)
        .output()
        .unwrap()
        .status
        .success());

    let mut broker = Broker::open(&db).unwrap();
    broker
        .revoke_identity(&Identity::new(Kind::Node, "same").unwrap())
        .unwrap();
    drop(broker);
    assert!(!command(&db, "node", "same", OTHER_KEY)
        .output()
        .unwrap()
        .status
        .success());

    let connection = Connection::open(db).unwrap();
    let row: (Vec<u8>, i64) = connection
        .query_row(
            "SELECT public_key, revoked FROM identities WHERE kind='node' AND name='same'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(hex::encode(row.0), KEY);
    assert_eq!(row.1, 1);
    let count: i64 = connection
        .query_row("SELECT count(*) FROM identities", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
    let audit: i64 = connection
        .query_row(
            "SELECT count(*) FROM audit WHERE event='registered'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audit, 2);
}

#[test]
fn invalid_input_fails_before_database_creation() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    for (kind, name, key) in [
        ("bad", "valid", KEY),
        ("node", "../bad", KEY),
        ("agent", "", KEY),
        ("agent", "valid", "00"),
        (
            "agent",
            "valid",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        ),
        (
            "agent",
            "valid",
            "0100000000000000000000000000000000000000000000000000000000000000",
        ),
    ] {
        let output = command(&db, kind, name, key).output().unwrap();
        assert!(!output.status.success(), "accepted invalid input");
        assert!(!output.stderr.is_empty());
        assert!(!db.exists());
    }
    let invalid_point = (0..=u8::MAX)
        .map(|byte| [byte; 32])
        .find(|bytes| ed25519_dalek::VerifyingKey::from_bytes(bytes).is_err())
        .unwrap();
    assert!(!command(&db, "agent", "valid", &hex::encode(invalid_point))
        .output()
        .unwrap()
        .status
        .success());
    assert!(!db.exists());
    let output = command(&db, "node", "valid", KEY)
        .arg("extra")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!db.exists());
}

#[test]
fn concurrent_enrollment_has_one_winner() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    drop(Broker::open(&db).unwrap());
    let mut first = command(&db, "agent", "race", KEY).spawn().unwrap();
    let mut second = command(&db, "agent", "race", OTHER_KEY).spawn().unwrap();
    let results = [
        first.wait().unwrap().success(),
        second.wait().unwrap().success(),
    ];
    assert_eq!(results.into_iter().filter(|success| *success).count(), 1);
    let connection = Connection::open(db).unwrap();
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM identities WHERE name='race'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn aaa_node_identity_enrollment_authentication_and_revocation_are_isolated() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("aaa-broker.sqlite");
    let seed = rand::random::<[u8; 32]>();
    let key = SigningKey::from_bytes(&seed);
    let identity = Identity::new(Kind::Node, "aaa").unwrap();
    let mut broker = Broker::open(&db).unwrap();

    broker
        .register(&identity, key.verifying_key().to_bytes())
        .unwrap();
    let challenge = broker.challenge(&identity).unwrap();
    let signature = key.sign(&challenge_message(&challenge)).to_bytes();
    let issued = broker.authenticate(&challenge, &signature).unwrap();
    assert!(issued.expires_at > 0);

    let unrelated = Identity::new(Kind::Agent, "aaa").unwrap();
    assert!(matches!(broker.challenge(&unrelated), Err(Error::Rejected)));

    broker.revoke_identity(&identity).unwrap();
    assert!(matches!(broker.challenge(&identity), Err(Error::Rejected)));
    let nonce = [0x5a; 32];
    let request = b"ale/request/v1\0aaa/read-only-inventory";
    let signature = key
        .sign(&request_message(&issued.credential, &nonce, request))
        .to_bytes();
    assert!(matches!(
        broker.authorize_request(&issued.credential, nonce, request, &signature),
        Err(Error::Rejected)
    ));
}
