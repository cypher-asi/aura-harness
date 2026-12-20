//! Local transport for full and model-only claims.

use std::path::Path;
#[cfg(unix)]
use std::{path::PathBuf, sync::Arc};

#[cfg(unix)]
use super::{model_claim, write_git_files, CloudNode, NodeClaim, MAX_CLAIM_BYTES};

/// Serve one full claim or framed model-only update per connection.
///
/// # Errors
///
/// When the socket can't be bound.
#[cfg(unix)]
pub async fn serve_claims(node: Arc<CloudNode>, path: PathBuf, port: u16) -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = bind_claims(&path).await?;
    tracing::info!(socket = %path.display(), "cloud node waiting for its claim");
    loop {
        let (mut stream, _) = listener.accept().await?;
        let node = Arc::clone(&node);
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let read = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                (&mut stream)
                    .take(MAX_CLAIM_BYTES as u64 + 1)
                    .read_to_end(&mut buf),
            )
            .await;
            let answer = match read {
                #[cfg(target_os = "linux")]
                Ok(Ok(_))
                    if buf == b"recovery-proof-v1"
                        && stream.peer_cred().is_ok_and(|p| p.uid() == 0) =>
                {
                    node.recovery_proof().unwrap_or_default()
                }
                Ok(Ok(n)) if n > MAX_CLAIM_BYTES => b"{\"error\":\"claim too large\"}".to_vec(),
                Ok(Ok(_)) if buf.starts_with(model_claim::PREFIX) => node.model_answer(&buf),
                Ok(Ok(_)) => match serde_json::from_slice::<NodeClaim>(&buf) {
                    Ok(claim) => {
                        if let (Some(git), Some(home)) = (claim.git.clone(), node.home.clone()) {
                            let written =
                                tokio::task::spawn_blocking(move || write_git_files(&home, &git))
                                    .await
                                    .map_err(std::io::Error::other)
                                    .and_then(|written| written);
                            if let Err(err) = written {
                                tracing::warn!(error = %err, "could not write the machine's git settings; pushes will fail");
                            }
                        }
                        serde_json::to_vec(&node.apply_claim(claim, port)).unwrap_or_default()
                    }
                    Err(err) => format!("{{\"error\":\"bad claim: {err}\"}}").into_bytes(),
                },
                Ok(Err(err)) => format!("{{\"error\":\"read failed: {err}\"}}").into_bytes(),
                Err(_) => b"{\"error\":\"timed out\"}".to_vec(),
            };
            let _ = stream.write_all(&answer).await;
            let _ = stream.shutdown().await;
        });
    }
}

/// Send `claim` (JSON) to the node listening on `path` and return its
/// answer. Used by `aura node claim --stdin`.
///
/// # Errors
///
/// When the node is not listening or answers with an error.
#[cfg(unix)]
pub async fn send_claim(path: &Path, claim: &[u8]) -> anyhow::Result<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::net::UnixStream::connect(path),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timed out connecting to {}", path.display()))??;
    stream.write_all(claim).await?;
    stream.shutdown().await?;
    let mut answer = Vec::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        stream.read_to_end(&mut answer),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timed out waiting for the node's answer"))??;
    if answer.starts_with(b"{\"error\"") {
        anyhow::bail!("{}", String::from_utf8_lossy(&answer));
    }
    Ok(answer)
}

/// Claims need a Unix socket; cloud machines are Linux.
#[cfg(not(unix))]
pub async fn send_claim(_path: &Path, _claim: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::bail!("aura node claim needs a Unix socket")
}

#[cfg(unix)]
async fn bind_claims(path: &Path) -> anyhow::Result<tokio::net::UnixListener> {
    use std::os::unix::fs::PermissionsExt;

    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    // A stale socket from an earlier run (or a snapshot) blocks the bind.
    let _ = tokio::fs::remove_file(path).await;
    let listener = tokio::net::UnixListener::bind(path)?;
    tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).await?;
    Ok(listener)
}
