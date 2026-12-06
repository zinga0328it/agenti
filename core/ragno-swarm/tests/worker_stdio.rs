use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

fn run(input: &[u8]) -> (bool, Vec<Value>) {
    let path = std::env::temp_dir().join(format!(
        "ragno-worker-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut key = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    write!(key, "{}", hex::encode([9u8; 32])).unwrap();
    drop(key);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ragno-swarm-worker"))
        .args(["200::1", "22", "test", "/fake/ssh-key", "/fake/known-hosts"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let result = child.wait_with_output().unwrap();
    fs::remove_file(path).unwrap();
    let reports = result
        .stdout
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect();
    (result.status.success(), reports)
}

#[test]
fn stdio_rejects_invalid_frames_without_contacting_zinga() {
    let (success, reports) =
        run(b"{bad}\n{\"id\":\"abc\",\"agent\":\"unknown\",\"description\":\"x\"}\n");
    assert!(success);
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["error"], "invalid_json");
    assert_eq!(reports[1]["id"], "abc");
    assert_eq!(reports[1]["error"], "unknown_agent");
}

#[test]
fn stdio_enforces_framing_and_size() {
    let (success, reports) = run(b"{}");
    assert!(!success);
    assert_eq!(reports[0]["error"], "incomplete_message");
    let (success, reports) = run(&vec![b'x'; 16 * 1024 + 1]);
    assert!(!success);
    assert_eq!(reports[0]["error"], "message_too_large");
}

#[test]
fn stdio_stops_after_message_limit() {
    let (success, reports) = run(&b"{}\n".repeat(101));
    assert!(success);
    assert_eq!(reports.len(), 100);
}
