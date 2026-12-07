use crate::zinga::{Client, Error, Identity, Kind, SshTransport};
use ed25519_dalek::{SigningKey, VerifyingKey};
use std::{path::Path, time::Duration};
use zeroize::Zeroizing;

pub async fn issue_envelope(home: &Path, job: &[u8]) -> Result<Vec<u8>, Error> {
    let output = tokio::process::Command::new("/usr/bin/openssl")
        .args(["pkey", "-in"])
        .arg(home.join(".local/state/ale-swarm/identity/ale.pem"))
        .args(["-outform", "DER"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .await
        .map_err(|_| Error::System)?;

    let der = Zeroizing::new(output.stdout);
    let prefix = hex::decode("302e020100300506032b657004220420").map_err(|_| Error::Invalid)?;

    if !output.status.success() || der.len() != 48 || !der.starts_with(&prefix) {
        return Err(Error::Invalid);
    }

    let seed: &[u8; 32] = der[16..].try_into().map_err(|_| Error::Invalid)?;

    let key = SigningKey::from_bytes(seed);
    let d = home.join(".config/ale-swarm/lab-v1");

    let public: [u8; 32] = std::fs::read(d.join("zinga_public.key"))
        .map_err(|_| Error::Invalid)?
        .try_into()
        .map_err(|_| Error::Invalid)?;

    let trusted = VerifyingKey::from_bytes(&public).map_err(|_| Error::Invalid)?;

    let transport = SshTransport {
        host: "200:ed19:e37f:e950:589b:3b1f:8e9:cead"
            .parse()
            .map_err(|_| Error::Invalid)?,
        port: 2323,
        user: "zinga-identity".into(),
        identity_file: home.join(".ssh/id_ed25519_swarm_zinga"),
        known_hosts: d.join("zinga_known_hosts"),
        timeout: Duration::from_secs(12),
    };

    let identity = Identity {
        kind: Kind::Node,
        name: "ale".into(),
    };

    let mut client = Client::new(transport, identity, key)?;
    client.authenticate().await?;
    let permit = client.request_lab_permit(job, &trusted).await?;
    client.revoke().await?;

    serde_json::to_vec(&serde_json::json!({
        "job": hex::encode(job),
        "permit": permit
    }))
    .map_err(|_| Error::Invalid)
}
