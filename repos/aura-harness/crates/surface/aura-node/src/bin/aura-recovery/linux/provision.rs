//! Privileged, one-shot entry point, only for enrolled isolated images.
//! It publishes credentials, not a process: PID 1 owns socket activation.
use super::*;
use std::os::unix::fs::MetadataExt;
use tokio::fs;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    isolated_node_uid: u32,
    endpoint: String,
}

async fn trusted(path: &str) -> Result<std::fs::Metadata> {
    let metadata = fs::symlink_metadata(path).await?;
    ensure!(metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0);
    Ok(metadata)
}

async fn identify(uid: u32) -> Result<(Peer, UnixStream)> {
    let stream = UnixStream::connect("/var/lib/aura/node.sock").await?;
    let cred = stream.peer_cred()?;
    let pid = cred.pid().context("missing peer PID")?;
    ensure!(uid != 0 && cred.uid() == uid && pid > 1);
    let start = authority::start(pid).await?;
    let expected = trusted("/usr/local/bin/aura").await?;
    let actual = fs::metadata(format!("/proc/{pid}/exe")).await?;
    ensure!(expected.dev() == actual.dev() && expected.ino() == actual.ino());
    let peer = Peer { uid, pid, start };
    peer.authenticate(&stream).await?;
    Ok((peer, stream))
}

pub(super) async fn install() -> Result<()> {
    const POLICY: &str = "/etc/aura/recovery-policy.json";
    ensure!(trusted(POLICY).await?.len() <= 4096);
    let policy: Policy = serde_json::from_slice(&fs::read(POLICY).await?)?;
    let mut assignment = Vec::new();
    tokio::io::stdin()
        .take(16385)
        .read_to_end(&mut assignment)
        .await?;
    ensure!(assignment.len() <= 16384);
    let config: Config = serde_json::from_slice(&assignment)?;
    ensure!(config.endpoint == policy.endpoint && config.endpoint.starts_with("https://"));
    let (peer, _) = identify(policy.isolated_node_uid).await?;
    let dir = tokio::task::spawn_blocking(|| {
        tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir_in("/run")
    })
    .await??;
    fs::write(dir.path().join("peer"), serde_json::to_vec(&peer)?).await?;
    fs::write(dir.path().join("assignment"), assignment).await?;
    // All valid installations are nonempty directories. Never replace one,
    // even on repeated provision or after a lost provider response.
    fs::rename(dir.path(), "/run/aura-recovery").await?;
    Ok(())
}

/// Root-only provider command. Never forward a token or trust a replacement
/// process, even one running the same binary and listening at the same path.
pub(super) async fn probe() -> Result<()> {
    let pinned: Peer = serde_json::from_slice(&fs::read("/run/aura-recovery/peer").await?)?;
    let (_, mut stream) = identify(pinned.uid).await?;
    pinned.authenticate(&stream).await?;
    stream.write_all(b"recovery-proof-v1").await?;
    stream.shutdown().await?;
    let mut proof = Vec::new();
    (&mut stream).take(4097).read_to_end(&mut proof).await?;
    ensure!(!proof.is_empty() && proof.len() <= 4096);
    pinned.authenticate(&stream).await?;
    let mut stdout = tokio::io::stdout();
    stdout.write_all(&proof).await?;
    stdout.flush().await?;
    Ok(())
}
