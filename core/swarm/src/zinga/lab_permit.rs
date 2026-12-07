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
