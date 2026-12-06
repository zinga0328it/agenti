use identity_broker::{Broker, Identity, Kind};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

const USAGE: &str = "Usage: zinga-identity-revoke <database> <node|agent> <name>";

fn revoke(args: Vec<OsString>) -> Result<(), String> {
    let [database, kind, name]: [OsString; 3] = args
        .try_into()
        .map_err(|_| format!("invalid arguments\n{USAGE}"))?;
    if database.is_empty() || database == ":memory:" {
        return Err("database must be an existing file".into());
    }
    let kind = match kind.to_str() {
        Some("node") => Kind::Node,
        Some("agent") => Kind::Agent,
        _ => return Err("kind must be node or agent".into()),
    };
    let name = name.to_str().ok_or("name must be UTF-8")?;
    let identity = Identity::new(kind, name).map_err(|_| "invalid identity name")?;
    let mut broker = Broker::open_existing(PathBuf::from(database))
        .map_err(|error| format!("cannot open existing database: {error}"))?;
    broker
        .revoke_identity(&identity)
        .map_err(|error| format!("revocation failed: {error}"))?;
    println!("identity revoked");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match revoke(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
