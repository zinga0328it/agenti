use identity_broker::Broker;
use std::{
    fs::OpenOptions,
    io::{ErrorKind, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

fn command(path: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zinga-identity-v1"));
    command.env("ZINGA_IDENTITY_BROKER_DB", path);
    command
}

#[test]
fn process_load_shares_global_rate_limit() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    Broker::open(&db).unwrap();
    for _ in 0..125 {
        let output = command(&db).stdin(Stdio::null()).output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"{\"status\":\"rejected\"}\n");
    }
    let db = rusqlite::Connection::open(db).unwrap();
    let (count, blocked): (i64, i64) = db
        .query_row(
            "SELECT count, blocked_until FROM rate_limits WHERE scope='global'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(count, 120);
    assert!(blocked > 0);
    let audit: i64 = db
        .query_row(
            "SELECT count(*) FROM audit WHERE event='rate_blocked'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit, 1);
}

#[test]
fn stalled_processes_are_bounded_and_slots_released_on_exit() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    Broker::open(&db).unwrap();
    let mut children = Vec::new();
    for _ in 0..16 {
        children.push(
            command(&db)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }

    let slots = dir.path().join("broker.sqlite.slots");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let locked = (0..16)
            .filter(|i| {
                let Ok(file) = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(slots.join(i.to_string()))
                else {
                    return false;
                };
                file.try_lock().is_err()
            })
            .count();
        let admitted = rusqlite::Connection::open(&db)
            .unwrap()
            .query_row(
                "SELECT count FROM rate_limits WHERE scope='global'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0);
        if locked == 16 && admitted == 16 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "processes failed to acquire slots"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let output = command(&db).stdin(Stdio::null()).output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"{\"status\":\"rejected\"}\n");
    let mut child = children.pop().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let output = command(&db).stdin(Stdio::null()).output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"{\"status\":\"rejected\"}\n");
    for mut child in children {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    let db = rusqlite::Connection::open(db).unwrap();
    let count: i64 = db
        .query_row(
            "SELECT count FROM rate_limits WHERE scope='global'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 17);
}

#[test]
fn incomplete_frame_times_out_and_releases_slot() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    Broker::open(&db).unwrap();
    let mut child = command(&db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = child.stdin.take().unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }

        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("input deadline was not enforced");
        }
        thread::sleep(Duration::from_millis(50));
    };
    drop(input);
    assert!(!status.success());
    let output = child.wait_with_output().unwrap();
    assert!(output.stdout.is_empty());
    let output = command(&db).stdin(Stdio::null()).output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"{\"status\":\"rejected\"}\n");
}

#[test]
fn blocked_output_times_out() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("broker.sqlite");
    Broker::open(&db).unwrap();
    let (mut output, _reader) = UnixStream::pair().unwrap();
    output.set_nonblocking(true).unwrap();
    loop {
        match output.write(&[0; 4096]) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => break,
            Err(error) => panic!("socket fill failed: {error}"),
        }
    }
    output.set_nonblocking(false).unwrap();
    let fd: OwnedFd = output.into();
    let mut child = command(&db)
        .stdin(Stdio::null())
        .stdout(Stdio::from(fd))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(!status.success());
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("output deadline was not enforced");
        }
        thread::sleep(Duration::from_millis(50));
    }
}
