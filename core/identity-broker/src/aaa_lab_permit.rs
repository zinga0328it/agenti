use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DOMAIN: &[u8] = b"ale-swarm/zinga/aaa/task/v1\0";
pub const PERMIT_LIFETIME: i64 = 90;

pub fn valid_scope(specialist: &str, operation: &str) -> bool {
    matches!(
        (specialist, operation),
        ("aaa-hardware", "hardware")
            | ("aaa-boot", "boot")
            | ("aaa-services", "services")
            | ("aaa-network", "network")
            | ("aaa-yggdrasil", "yggdrasil")
            | ("aaa-edge-network", "edge_network")
            | ("aaa-identity", "identity")
            | ("aaa-security", "security")
            | ("aaa-containers", "containers")
            | ("aaa-postgresql", "postgresql")
            | ("aaa-application", "application")
            | ("aaa-python", "python")
            | ("aaa-dipendenti-api", "dipendenti_api")
            | ("aaa-ftth", "ftth")
            | ("aaa-torciabook", "torciabook")
            | ("aaa-backup", "backup")
            | ("aaa-scheduling", "scheduling")
            | ("aaa-observability", "observability")
            | ("aaa-updates", "updates")
            | ("aaa-peripherals", "peripherals")
    )
}

pub fn canonical_json_payload(payload: &[u8]) -> Option<Vec<u8>> {
    let value: serde_json::Value = serde_json::from_slice(payload).ok()?;
    serde_json::to_vec(&value).ok()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AaaLabPermit {
    pub sender: String,
    pub recipient: String,
    pub specialist: String,
    pub operation: String,
    pub payload_sha256: String,
    pub issued_at: i64,
    pub expires_at: i64,
    pub nonce: String,
    pub signature: String,
}

pub fn permit_message(permit: &AaaLabPermit) -> Vec<u8> {
    let mut message = DOMAIN.to_vec();
    for field in [
        permit.sender.as_bytes(),
        permit.recipient.as_bytes(),
        permit.specialist.as_bytes(),
        permit.operation.as_bytes(),
        permit.payload_sha256.as_bytes(),
        &permit.issued_at.to_be_bytes(),
        &permit.expires_at.to_be_bytes(),
        permit.nonce.as_bytes(),
    ] {
        message.extend_from_slice(&(field.len() as u64).to_be_bytes());
        message.extend_from_slice(field);
    }
    message
}

#[allow(clippy::too_many_arguments)]
pub fn sign_permit(
    signing_key: &SigningKey,
    sender: &str,
    recipient: &str,
    specialist: &str,
    operation: &str,
    payload: &[u8],
    nonce: [u8; 32],
    issued_at: i64,
) -> Option<AaaLabPermit> {
    let expires_at = issued_at.checked_add(PERMIT_LIFETIME)?;
    let mut permit = AaaLabPermit {
        sender: sender.to_owned(),
        recipient: recipient.to_owned(),
        specialist: specialist.to_owned(),
        operation: operation.to_owned(),
        payload_sha256: hex::encode(Sha256::digest(payload)),
        issued_at,
        expires_at,
        nonce: hex::encode(nonce),
        signature: String::new(),
    };
    permit.signature = hex::encode(signing_key.sign(&permit_message(&permit)).to_bytes());
    Some(permit)
}

#[cfg(test)]
mod canonical_payload_tests {
    use super::*;

    #[test]
    fn canonical_payload_ignores_property_order_and_whitespace() {
        let compact = br#"{"check":"python","extra":1}"#;
        let reordered = br#"{ "extra" : 1, "check" : "python" }"#;
        assert_eq!(
            canonical_json_payload(compact).unwrap(),
            canonical_json_payload(reordered).unwrap()
        );
        assert!(canonical_json_payload(br#"{not-json}"#).is_none());
    }
}

pub fn verify_permit(
    permit: &AaaLabPermit,
    verifying_key: &VerifyingKey,
    now: i64,
    payload: &[u8],
) -> bool {
    if permit.sender != "node:ale"
        || permit.recipient != "aaa"
        || !valid_scope(&permit.specialist, &permit.operation)
        || permit.issued_at < 0
        || permit.issued_at > now
        || permit.expires_at <= now
        || permit.issued_at.checked_add(PERMIT_LIFETIME) != Some(permit.expires_at)
        || permit.payload_sha256 != hex::encode(Sha256::digest(payload))
        || permit.nonce.len() != 64
        || permit
            .nonce
            .as_bytes()
            .iter()
            .any(|byte| !byte.is_ascii_hexdigit())
    {
        return false;
    }
    let Ok(bytes) = hex::decode(&permit.signature) else {
        return false;
    };
    let Ok(signature) = <[u8; 64]>::try_from(bytes) else {
        return false;
    };
    verifying_key
        .verify_strict(&permit_message(permit), &Signature::from_bytes(&signature))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;

    #[test]
    fn specialist_scope_allowlist_has_twenty_exact_pairs() {
        let scopes = [
            ("aaa-hardware", "hardware"),
            ("aaa-boot", "boot"),
            ("aaa-services", "services"),
            ("aaa-network", "network"),
            ("aaa-yggdrasil", "yggdrasil"),
            ("aaa-edge-network", "edge_network"),
            ("aaa-identity", "identity"),
            ("aaa-security", "security"),
            ("aaa-containers", "containers"),
            ("aaa-postgresql", "postgresql"),
            ("aaa-application", "application"),
            ("aaa-python", "python"),
            ("aaa-dipendenti-api", "dipendenti_api"),
            ("aaa-ftth", "ftth"),
            ("aaa-torciabook", "torciabook"),
            ("aaa-backup", "backup"),
            ("aaa-scheduling", "scheduling"),
            ("aaa-observability", "observability"),
            ("aaa-updates", "updates"),
            ("aaa-peripherals", "peripherals"),
        ];
        assert_eq!(scopes.len(), 20);
        assert!(scopes
            .iter()
            .all(|(specialist, operation)| valid_scope(specialist, operation)));
        assert!(!valid_scope("aaa-hardware", "services"));
        assert!(!valid_scope("aaa-unlisted", "hardware"));
    }

    #[test]
    fn aaa_permit_rejects_wrong_recipient_expiry_and_altered_payload() {
        let key = SigningKey::from_bytes(&[88; 32]);
        let payload = br#"{"check":"python"}"#;
        let permit = sign_permit(
            &key,
            "node:ale",
            "aaa",
            "aaa-python",
            "python",
            payload,
            [7; 32],
            1_800_000_000,
        )
        .unwrap();
        assert!(verify_permit(
            &permit,
            &key.verifying_key(),
            1_800_000_001,
            payload
        ));

        let mut wrong_recipient = permit.clone();
        wrong_recipient.recipient = "ragno".into();
        wrong_recipient.signature =
            hex::encode(key.sign(&permit_message(&wrong_recipient)).to_bytes());
        assert!(!verify_permit(
            &wrong_recipient,
            &key.verifying_key(),
            1_800_000_001,
            payload
        ));
        assert!(!verify_permit(
            &permit,
            &key.verifying_key(),
            1_800_000_091,
            payload
        ));
        assert!(!verify_permit(
            &permit,
            &key.verifying_key(),
            1_800_000_001,
            br#"{"check":"shell"}"#
        ));
    }
}
