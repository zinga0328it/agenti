use ed25519_dalek::VerifyingKey;
use identity_broker::{Broker, Identity, Kind};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

const USAGE: &str =
    "Usage: zinga-identity-enroll <database> <node|agent> <name> <ed25519-public-key-hex>";

fn enroll(args: Vec<OsString>) -> Result<(), String> {
    let [database, kind, name, public_key]: [OsString; 4] = args
        .try_into()
        .map_err(|_| format!("invalid arguments\n{USAGE}"))?;
    if database.is_empty() {
        return Err("database path must not be empty".into());
    }
    let kind = match kind.to_str() {
        Some("node") => Kind::Node,
        Some("agent") => Kind::Agent,
        _ => return Err("kind must be node or agent".into()),
    };
    let name = name.to_str().ok_or("name must be UTF-8")?;
    let identity = Identity::new(kind, name).map_err(|_| "invalid identity name")?;
    let public_key = public_key.to_str().ok_or("public key must be ASCII hex")?;
    if public_key.len() != 64 {
        return Err("public key must be exactly 32 bytes encoded as hex".into());
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(public_key, &mut bytes).map_err(|_| "invalid public key hex")?;
    let key = VerifyingKey::from_bytes(&bytes).map_err(|_| "invalid Ed25519 public key")?;
    if key.is_weak() {
        return Err("weak Ed25519 public key".into());
    }

    let mut broker = Broker::open(PathBuf::from(database))
        .map_err(|error| format!("cannot open database: {error}"))?;
    broker
        .register(&identity, bytes)
        .map_err(|error| format!("registration failed (identity may already exist): {error}"))?;
    println!("identity registered");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match enroll(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
