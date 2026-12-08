use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DOMAIN: &[u8] = b"ale-swarm/zinga/aaa/task/v1\0";
pub const PERMIT_LIFETIME: i64 = 90;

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

pub fn verify_permit(
    permit: &AaaLabPermit,
    verifying_key: &VerifyingKey,
    now: i64,
    payload: &[u8],
) -> bool {
    if permit.sender != "node:ale"
        || permit.recipient != "aaa"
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
