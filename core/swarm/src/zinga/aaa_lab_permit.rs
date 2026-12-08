use super::*;
use ed25519_dalek::{Signature, VerifyingKey};

pub const AAA_DOMAIN: &[u8] = b"ale-swarm/zinga/aaa/task/v1\0";
const PERMIT_LIFETIME: i64 = 90;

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

impl AaaLabPermit {
    pub fn verify(&self, payload: &[u8], key: &VerifyingKey) -> Result<(), Error> {
        let now = time()?;
        if self.sender != "node:ale"
            || self.recipient != "aaa"
            || !valid_scope(&self.specialist, &self.operation)
            || self.issued_at < 0
            || self.issued_at > now
            || self.expires_at <= now
            || self.issued_at.checked_add(PERMIT_LIFETIME) != Some(self.expires_at)
            || self.nonce.len() != 64
            || !self.nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
            || self.payload_sha256 != hex::encode(Sha256::digest(payload))
        {
            return Err(Error::Rejected);
        }

        let mut message = AAA_DOMAIN.to_vec();
        for field in [
            self.sender.as_bytes(),
            self.recipient.as_bytes(),
            self.specialist.as_bytes(),
            self.operation.as_bytes(),
            self.payload_sha256.as_bytes(),
            &self.issued_at.to_be_bytes(),
            &self.expires_at.to_be_bytes(),
            self.nonce.as_bytes(),
        ] {
            message.extend_from_slice(&(field.len() as u64).to_be_bytes());
            message.extend_from_slice(field);
        }
        let signature = Signature::from_bytes(&decode::<64>(&self.signature)?);
        key.verify_strict(&message, &signature)
            .map_err(|_| Error::Rejected)
    }
}

impl<T: Transport> Client<T> {
    pub async fn request_aaa_lab_permit(
        &mut self,
        specialist: &str,
        operation: &str,
        payload: &[u8],
        trusted_key: &VerifyingKey,
    ) -> Result<AaaLabPermit, Error> {
        if self.identity.kind != Kind::Node
            || self.identity.name != "ale"
            || !valid_scope(specialist, operation)
            || payload.is_empty()
            || payload.len() > 8192
        {
            return Err(Error::Invalid);
        }

        let request =
            canonical_request("aaa", "execute_aaa_check", specialist.as_bytes(), payload)?;
        let credential = self.credential.take().ok_or(Error::Rejected)?;
        if credential.expires_at <= time()? {
            return Err(Error::Rejected);
        }

        let mut nonce = [0; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        message.extend_from_slice(&nonce);
        message.extend_from_slice(&Sha256::digest(&request));
        let signature = hex::encode(self.key.sign(&message).to_bytes());

        match self
            .exchange(Request::AaaLabPermit {
                credential: &hex::encode(credential.bytes.as_ref()),
                nonce: &hex::encode(nonce),
                specialist,
                operation,
                payload: &hex::encode(payload),
                signature: &signature,
            })
            .await?
        {
            Response::AaaLabPermitIssued {
                identity,
                permit,
                replacement,
            } if identity == self.identity => {
                permit
                    .verify(payload, trusted_key)
                    .map_err(|_| Error::InvalidAaaPermit)?;
                self.credential = Some(match replacement {
                    Some(value) => issued(value)?,
                    None => credential,
                });
                Ok(permit)
            }
            Response::Rejected => Err(Error::AaaPermitRejected),
            _ => Err(Error::Protocol),
        }
    }
}

#[cfg(test)]
mod scope_tests {
    use super::valid_scope;

    #[test]
    fn exactly_twenty_specialist_operation_pairs_are_allowed() {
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
}
