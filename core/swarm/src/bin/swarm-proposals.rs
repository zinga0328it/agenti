use chrono::DateTime;
use std::path::Path;
use swarm::{proposal, Database};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: swarm-proposals <approve|reject|request-revision> --db PATH --id ID --revision N --fingerprint SHA256 --operator LABEL --reason TEXT [--expires RFC3339]";
    let command = args.first().ok_or(usage)?;
    let decision = match command.as_str() {
        "approve" => "approved",
        "reject" => "rejected",
        "request-revision" => "revision_requested",
        _ => return Err(usage.into()),
    };
    let mut options = std::collections::HashMap::new();
    for pair in args[1..].chunks(2) {
        if pair.len() != 2
            || !matches!(
                pair[0].as_str(),
                "--db"
                    | "--id"
                    | "--revision"
                    | "--fingerprint"
                    | "--operator"
                    | "--reason"
                    | "--expires"
            )
            || options.insert(pair[0].as_str(), pair[1].as_str()).is_some()
        {
            return Err(usage.into());
        }
    }
    let required = |key| options.get(key).copied().ok_or(usage);
    let path = Path::new(required("--db")?);
    if !path.is_file() {
        return Err("The existing proposal database is required.".into());
    }
    let revision: i64 = required("--revision")?.parse()?;
    let expiry = options
        .get("--expires")
        .map(|s| DateTime::parse_from_rfc3339(s).map(|d| d.timestamp()))
        .transpose()?;
    let db = Database::new(path).await?;
    db.init_schema().await?;
    proposal::decide(
        &db,
        proposal::DecisionRequest {
            id: required("--id")?,
            revision,
            hash: required("--fingerprint")?,
            decision,
            operator: required("--operator")?,
            reason: required("--reason")?,
            expires_at: expiry,
        },
    )
    .await?;
    println!("Decision recorded.");
    Ok(())
}
