use super::*;
use ed25519_dalek::{Signature, VerifyingKey};

const DOMAIN: &[u8] = b"ale-swarm/zinga/ale/ragno/lab/development/v1\0";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabPermit {
    pub job_sha256: String,
    pub issued_at: i64,
    pub expires_at: i64,
    pub signature: String,
}

impl LabPermit {
    pub fn verify(&self, job: &[u8], key: &VerifyingKey) -> Result<(), Error> {
        let now = time()?;
        let digest = Sha256::digest(job);

        if self.issued_at < 0
            || self.issued_at > now
            || self.expires_at <= now
            || self.issued_at.checked_add(90) != Some(self.expires_at)
            || self.job_sha256 != hex::encode(digest)
        {
            return Err(Error::Rejected);
        }

        let mut msg = DOMAIN.to_vec();
        msg.extend_from_slice(&digest);
        msg.extend_from_slice(&self.issued_at.to_be_bytes());
        msg.extend_from_slice(&self.expires_at.to_be_bytes());

        let sig = Signature::from_bytes(&decode::<64>(&self.signature)?);

        key.verify_strict(&msg, &sig).map_err(|_| Error::Rejected)
    }
}

impl<T: Transport> Client<T> {
    pub async fn request_lab_permit(
        &mut self,
        job: &[u8],
        trusted_key: &VerifyingKey,
    ) -> Result<LabPermit, Error> {
        if job.is_empty()
            || job.len() > 8192
            || self.identity.kind != Kind::Node
            || self.identity.name != "ale"
        {
            return Err(Error::Invalid);
        }

        let request = canonical_request("ragno", "execute_lab", b"lab-v1", job)?;

        let credential = self.credential.take().ok_or(Error::Rejected)?;

        if credential.expires_at <= time()? {
            return Err(Error::Rejected);
        }

        let mut nonce = [0; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;

        let mut msg = b"identity-broker/request/v1\0".to_vec();
        msg.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        msg.extend_from_slice(&nonce);
        msg.extend_from_slice(&Sha256::digest(&request));

        let signature = hex::encode(self.key.sign(&msg).to_bytes());
        let secret = Zeroizing::new(hex::encode(credential.bytes.as_ref()));

        match self
            .exchange(Request::LabPermit {
                credential: &secret,
                nonce: &hex::encode(nonce),
                job: &hex::encode(job),
                signature: &signature,
            })
            .await?
        {
            Response::LabPermitIssued {
                identity,
                permit,
                replacement,
            } if identity == self.identity => {
                permit.verify(job, trusted_key)?;

                self.credential = Some(match replacement {
                    Some(value) => issued(value)?,
                    None => credential,
                });

                Ok(permit)
            }
            _ => Err(Error::Rejected),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::Value;
    use std::{
        future::Future,
        pin::Pin,
        sync::{Arc, Mutex},
    };

    fn signed_permit(job: &[u8], issued_at: i64, expires_at: i64, key: &SigningKey) -> LabPermit {
        let digest = Sha256::digest(job);
        let mut message = DOMAIN.to_vec();
        message.extend_from_slice(&digest);
        message.extend_from_slice(&issued_at.to_be_bytes());
        message.extend_from_slice(&expires_at.to_be_bytes());
        LabPermit {
            job_sha256: hex::encode(digest),
            issued_at,
            expires_at,
            signature: hex::encode(key.sign(&message).to_bytes()),
        }
    }

    #[test]
    fn permit_verification_binds_job_and_signature() {
        let key = SigningKey::from_bytes(&[17; 32]);
        let job = b"read-only hostname check";
        let now = time().unwrap();
        let mut permit = signed_permit(job, now, now + 90, &key);

        assert!(permit.verify(job, &key.verifying_key()).is_ok());
        assert!(matches!(
            permit.verify(b"different job", &key.verifying_key()),
            Err(Error::Rejected)
        ));

        permit.signature = hex::encode([0; 64]);
        assert!(matches!(
            permit.verify(job, &key.verifying_key()),
            Err(Error::Rejected)
        ));
    }

    #[test]
    fn permit_verification_rejects_expiry_and_noncanonical_ttl() {
        let key = SigningKey::from_bytes(&[18; 32]);
        let job = b"read-only hostname check";
        let now = time().unwrap();
        let expired = signed_permit(job, now - 90, now, &key);
        assert!(matches!(
            expired.verify(job, &key.verifying_key()),
            Err(Error::Rejected)
        ));

        let wrong_ttl = signed_permit(job, now, now + 91, &key);
        assert!(matches!(
            wrong_ttl.verify(job, &key.verifying_key()),
            Err(Error::Rejected)
        ));
    }

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Option<Vec<u8>>>>);

    impl Transport for Capture {
        fn exchange<'a>(
            &'a self,
            frame: &'a [u8],
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>> {
            Box::pin(async move {
                *self.0.lock().unwrap() = Some(frame.to_vec());
                Ok(b"{\"status\":\"rejected\"}\n".to_vec())
            })
        }
    }

    #[tokio::test]
    async fn request_signature_is_bound_to_ragno_lab_destination() {
        let key = SigningKey::from_bytes(&[19; 32]);
        let capture = Capture::default();
        let mut client = Client::new(
            capture.clone(),
            Identity {
                kind: Kind::Node,
                name: "ale".into(),
            },
            key,
        )
        .unwrap();
        client.credential = Some(Credential {
            bytes: Zeroizing::new([20; 32]),
            expires_at: time().unwrap() + 60,
        });

        let job = b"read-only hostname check";
        assert!(matches!(
            client
                .request_lab_permit(job, &SigningKey::from_bytes(&[21; 32]).verifying_key())
                .await,
            Err(Error::Rejected)
        ));

        let frame = capture.0.lock().unwrap().clone().unwrap();
        let request: Value = serde_json::from_slice(&frame).unwrap();
        let credential = decode::<32>(request["credential"].as_str().unwrap()).unwrap();
        let nonce = decode::<32>(request["nonce"].as_str().unwrap()).unwrap();
        let job = hex::decode(request["job"].as_str().unwrap()).unwrap();
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential));
        message.extend_from_slice(&nonce);

        let destination_request =
            canonical_request("ragno", "execute_lab", b"lab-v1", &job).unwrap();
        message.extend_from_slice(&Sha256::digest(&destination_request));
        let signature =
            Signature::from_bytes(&decode::<64>(request["signature"].as_str().unwrap()).unwrap());
        assert!(client
            .key
            .verifying_key()
            .verify_strict(&message, &signature)
            .is_ok());

        let wrong_destination = canonical_request("aaa", "execute_lab", b"lab-v1", &job).unwrap();
        message.truncate(b"identity-broker/request/v1\0".len() + 32 + 32);
        message.extend_from_slice(&Sha256::digest(&wrong_destination));
        assert!(client
            .key
            .verifying_key()
            .verify_strict(&message, &signature)
            .is_err());
    }
}
