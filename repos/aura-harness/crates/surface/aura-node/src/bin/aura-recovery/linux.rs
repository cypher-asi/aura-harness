//! Recovery grants are single-operation, single-process and never cached. Only
//! the private staging repository uses transport. Never consult workspace Git.
mod authority;
mod commit;
mod git;
mod provision;
use anyhow::{ensure, Context, Result};
use authority::{Authority, Config, Grant, Peer};
use git::Stage;
use serde::{Deserialize, Serialize};
use std::{
    os::fd::AsFd,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

#[derive(Deserialize, Serialize, Clone, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    reference: String,
    sha: String,
}

#[derive(Deserialize, Serialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Checkpoint,
    Restore,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    node: String,
    member: String,
    operation: Operation,
    target: Option<Target>,
}

#[derive(Serialize)]
struct Lease {
    scope: Scope,
    repository_id: u64,
    expires_at: u64,
    previous: Option<String>,
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn oid(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && value.bytes().any(|b| b != b'0')
}

async fn write(socket: &mut UnixStream, frame: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(frame)?;
    socket.write_u16(bytes.len().try_into()?).await?;
    socket.write_all(&bytes).await?;
    Ok(())
}

pub(super) async fn run() -> Result<()> {
    if std::env::current_exe()?.ends_with("aura-recovery-probe") {
        return timeout(Duration::from_secs(4), provision::probe()).await?;
    }
    if std::env::current_exe()?.ends_with("aura-recovery-provision") {
        return timeout(Duration::from_secs(4), provision::install()).await?;
    }
    let fd = std::io::stdin().as_fd().try_clone_to_owned()?;
    let stream = std::os::unix::net::UnixStream::from(fd);
    stream.set_nonblocking(true)?;
    let socket = UnixStream::from_std(stream)?;
    let dir = std::path::PathBuf::from(
        std::env::var_os("CREDENTIALS_DIRECTORY").context("credentials unavailable")?,
    );
    let config: Config = serde_json::from_slice(&tokio::fs::read(dir.join("assignment")).await?)?;
    let peer: Peer = serde_json::from_slice(&tokio::fs::read(dir.join("peer")).await?)?;
    serve(socket, &peer, &config).await
}

async fn serve(mut socket: UnixStream, peer: &Peer, authority: &impl Authority) -> Result<()> {
    let (lease, grant, stage) =
        timeout(Duration::from_secs(10), open(&mut socket, peer, authority)).await??;
    let remaining = lease.expires_at.checked_sub(now()?).context("expired")?;
    timeout(Duration::from_secs(remaining), async {
        let published = transfer(&mut socket, peer, authority, &stage, &lease, &grant).await?;
        authorize(&socket, peer, authority, &lease.scope).await?;
        ensure!(now()? < lease.expires_at);
        write(
            &mut socket,
            &serde_json::json!({"verified":lease,"published":published}),
        )
        .await
    })
    .await?
}

async fn authorize(
    socket: &UnixStream,
    peer: &Peer,
    authority: &impl Authority,
    scope: &Scope,
) -> Result<Grant> {
    peer.authenticate(socket).await?;
    let binding = authority.binding();
    binding.validate(scope)?;
    let grant = authority.grant(scope.operation).await?;
    let time = now()?;
    ensure!(
        &grant.binding == binding
            && !grant.token.is_empty()
            && grant.expires_at > time
            && grant.expires_at <= time + 120
    );
    Ok(grant)
}

async fn open(
    socket: &mut UnixStream,
    peer: &Peer,
    authority: &impl Authority,
) -> Result<(Lease, Grant, Stage)> {
    peer.authenticate(socket).await?;
    let mut bytes = vec![0; usize::from(socket.read_u16().await?)];
    socket.read_exact(&mut bytes).await?;
    let mut scope: Scope = serde_json::from_slice(&bytes)?;
    let grant = authorize(socket, peer, authority, &scope).await?;
    let stage = Stage::new().await?;
    let previous = match (&scope.operation, &scope.target) {
        (Operation::Checkpoint, Some(target)) => {
            let old = stage.tip(&grant, &target.reference).await?;
            if let Some(sha) = &old {
                stage
                    .load(
                        &grant,
                        &Target {
                            reference: target.reference.clone(),
                            sha: sha.clone(),
                        },
                    )
                    .await?;
            }
            old
        }
        (Operation::Restore, None) => {
            scope.target = stage.newest(&grant).await?;
            None
        }
        _ => anyhow::bail!("invalid operation scope"),
    };
    let lease = Lease {
        scope,
        repository_id: grant.binding.repository_id,
        expires_at: grant.expires_at,
        previous,
    };
    ensure!(now()? < lease.expires_at);
    write(socket, &lease).await?;
    Ok((lease, grant, stage))
}

async fn transfer(
    socket: &mut UnixStream,
    peer: &Peer,
    authority: &impl Authority,
    stage: &Stage,
    lease: &Lease,
    grant: &Grant,
) -> Result<Option<String>> {
    let scope = &lease.scope;
    if scope.operation == Operation::Restore {
        if let Some(target) = &scope.target {
            stage.send(socket, &target.sha).await?;
        }
        ensure!(stage.newest(grant).await? == scope.target);
        return Ok(None);
    }
    let candidate = scope.target.as_ref().context("missing candidate")?;
    if let Some(previous) = &lease.previous {
        stage.send(socket, previous).await?;
    }
    let incoming = Stage::new().await?;
    let sha = incoming.receive(socket).await?;
    let reference = &candidate.reference;
    let commit = incoming.commit(&sha).await?;
    let time = commit::verify(&commit, reference, &scope.member)?;
    commit::candidate(&commit, &sha, &candidate.sha, lease.previous.as_deref())?;
    // Never acknowledge a save that cannot be selected as the newest tip.
    stage.check_selection(grant, reference, time).await?;
    let current = authorize(socket, peer, authority, scope).await?;
    ensure!(now()? < lease.expires_at);
    incoming
        .publish(&current, reference, &sha, lease.previous.as_deref())
        .await?;
    ensure!(incoming.tip(&current, reference).await?.as_ref() == Some(&sha));
    ensure!(
        incoming.newest(&current).await?
            == Some(Target {
                reference: reference.clone(),
                sha: sha.clone()
            })
    );
    Ok(Some(sha))
}
