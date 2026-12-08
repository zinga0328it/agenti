use crate::zinga::Error;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MAX_EXECUTOR_RESPONSE_BYTES: usize = 48 * 1024;

pub async fn execute(home: &Path, envelope: &[u8]) -> Result<String, Error> {
    if !home.is_absolute() || envelope.len() > 20000 {
        return Err(Error::Invalid);
    }

    tokio::time::timeout(Duration::from_secs(250), async {
        let mut child = tokio::process::Command::new("/usr/bin/ssh")
            .args([
                "-F",
                "/dev/null",
                "-6",
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "IdentitiesOnly=yes",
                "-o",
                "IdentityAgent=none",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "GlobalKnownHostsFile=/dev/null",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "ConnectTimeout=5",
            ])
            .arg("-o")
            .arg(format!(
                "UserKnownHostsFile={}",
                home.join(".config/ale-swarm/25553f9/known_hosts").display()
            ))
            .arg("-i")
            .arg(home.join(".ssh/id_ed25519_swarm_lab"))
            .arg("swarm-dispatch@200:34c2:23af:473b:b95:b157:d67b:fa3f")
            .arg("swarm-lab-execute")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Error::Unavailable)?;

        let mut input = child.stdin.take().ok_or(Error::Unavailable)?;
        input
            .write_all(envelope)
            .await
            .map_err(|_| Error::Unavailable)?;
        drop(input);

        let mut out = Vec::new();
        child
            .stdout
            .take()
            .ok_or(Error::Unavailable)?
            .take((MAX_EXECUTOR_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut out)
            .await
            .map_err(|_| Error::Unavailable)?;

        if out.len() > MAX_EXECUTOR_RESPONSE_BYTES {
            return Err(Error::Protocol);
        }

        if !child
            .wait()
            .await
            .map_err(|_| Error::Unavailable)?
            .success()
        {
            return Err(Error::Unavailable);
        }

        String::from_utf8(out).map_err(|_| Error::Protocol)
    })
    .await
    .map_err(|_| Error::Timeout)?
}
