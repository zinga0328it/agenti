use ed25519_dalek::VerifyingKey;
use std::path::PathBuf;
use std::time::Duration;
use swarm::zinga::{Client, Identity, Kind, SshTransport};

#[tokio::test]
async fn live_ale_requests_signed_aaa_python_permit() {
    if std::env::var("SWARM_AAA_LIVE_TEST").ok().as_deref() != Some("1") {
        return;
    }

    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let der = std::process::Command::new("/usr/bin/openssl")
        .args(["pkey", "-in"])
        .arg(home.join(".local/state/ale-swarm/identity/ale.pem"))
        .args(["-outform", "DER"])
        .output()
        .unwrap();
    let prefix = hex::decode("302e020100300506032b657004220420").unwrap();
    assert!(der.status.success());
    assert_eq!(der.stdout.len(), 48);
    assert!(der.stdout.starts_with(&prefix));
    let seed: [u8; 32] = der.stdout[16..].try_into().unwrap();
    let signing = ed25519_dalek::SigningKey::from_bytes(&seed);

    let public: [u8; 32] = std::fs::read(home.join(".config/ale-swarm/aaa-v1/zinga_public.key"))
        .unwrap()
        .try_into()
        .unwrap();
    let zinga_key = VerifyingKey::from_bytes(&public).unwrap();

    let transport = SshTransport {
        host: "200:ed19:e37f:e950:589b:3b1f:8e9:cead".parse().unwrap(),
        port: 2323,
        user: "zinga-identity".into(),
        identity_file: home.join(".ssh/id_ed25519_swarm_zinga"),
        known_hosts: home.join(".config/ale-swarm/lab-v1/zinga_known_hosts"),
        timeout: Duration::from_secs(12),
    };
    let mut client = Client::new(
        transport,
        Identity {
            kind: Kind::Node,
            name: "ale".into(),
        },
        signing,
    )
    .unwrap();
    client.authenticate().await.unwrap();
    let payload = br#"{"check":"python"}"#;
    let permit = client
        .request_aaa_lab_permit("aaa-python", "python", payload, &zinga_key)
        .await
        .unwrap();

    assert_eq!(permit.sender, "node:ale");
    assert_eq!(permit.recipient, "aaa");
    assert_eq!(permit.specialist, "aaa-python");
    assert_eq!(permit.operation, "python");
}
