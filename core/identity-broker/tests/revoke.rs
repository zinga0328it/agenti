use ed25519_dalek::{Signer, SigningKey};
use identity_broker::{challenge_message, request_message, Broker, Error, Identity, Kind};
use rusqlite::Connection;
use std::{path::Path, process::Command};
use tempfile::tempdir;

fn command(db: &Path, kind: &str, name: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zinga-identity-revoke"));
    command.arg(db).args([kind, name]);
    command
}

#[test]
fn revokes_identity_and_credentials_during_global_wire_block() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    let mut broker = Broker::open(&db).unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let target = Identity::new(Kind::Node, "same").unwrap();
    let other = Identity::new(Kind::Agent, "same").unwrap();
    for identity in [&target, &other] {
        broker
            .register(identity, key.verifying_key().to_bytes())
            .unwrap();
    }
    let credentials: Vec<_> = (0..2)
        .map(|_| {
            let challenge = broker.challenge(&target).unwrap();
            let signature = key.sign(&challenge_message(&challenge)).to_bytes();
            broker
                .authenticate(&challenge, &signature)
                .unwrap()
                .credential
        })
        .collect();
    let pending = broker.challenge(&target).unwrap();
    for _ in 0..120 {
        broker.admit_wire_request().unwrap();
    }
    assert!(matches!(broker.admit_wire_request(), Err(Error::Rejected)));
    let conn = Connection::open(&db).unwrap();
    let limits_before: (i64, i64, i64) = conn
        .query_row(
            "SELECT window_start, count, blocked_until FROM rate_limits WHERE scope='global'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();

    let output = command(&db, "node", "same").output().unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(matches!(broker.admit_wire_request(), Err(Error::Rejected)));
    let limits_after: (i64, i64, i64) = conn
        .query_row(
            "SELECT window_start, count, blocked_until FROM rate_limits WHERE scope='global'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(limits_before, limits_after);
    assert!(matches!(broker.challenge(&target), Err(Error::Rejected)));
    let signature = key.sign(&challenge_message(&pending)).to_bytes();
    assert!(matches!(
        broker.authenticate(&pending, &signature),
        Err(Error::Rejected)
    ));
    for credential in credentials {
        let nonce = [9; 32];
        let signature = key
            .sign(&request_message(&credential, &nonce, b"request"))
            .to_bytes();
        assert!(matches!(
            broker.authorize_request(&credential, nonce, b"request", &signature),
            Err(Error::Rejected)
        ));
    }
    assert!(broker.challenge(&other).is_ok());
    let (revoked, total): (i64, i64) = conn
        .query_row(
            "SELECT sum(revoked), count(*) FROM credentials WHERE kind='node' AND name='same'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((revoked, total), (2, 2));
    let audit: i64 = conn
        .query_row(
            "SELECT count(*) FROM audit WHERE event='identity_revoked' AND kind='node' AND name='same'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit, 1);
    assert!(!command(&db, "node", "same")
        .output()
        .unwrap()
        .status
        .success());
    assert!(!command(&db, "agent", "missing")
        .output()
        .unwrap()
        .status
        .success());
    assert!(command(&db, "agent", "same")
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn rejects_missing_database_and_invalid_arguments() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("missing.sqlite");
    for (kind, name) in [("node", "valid"), ("invalid", "valid"), ("agent", "../bad")] {
        let output = command(&db, kind, name).output().unwrap();
        assert!(!output.status.success());
        assert!(!output.stderr.is_empty());
        assert!(!db.exists());
    }
    assert!(!command(Path::new(":memory:"), "node", "valid")
        .output()
        .unwrap()
        .status
        .success());
    assert!(!command(&db, "node", "valid")
        .arg("extra")
        .output()
        .unwrap()
        .status
        .success());
    assert!(!db.exists());
    let empty = dir.path().join("empty.sqlite");
    drop(Connection::open(&empty).unwrap());
    assert!(!command(&empty, "node", "valid")
        .output()
        .unwrap()
        .status
        .success());
    let conn = Connection::open(empty).unwrap();
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
}
