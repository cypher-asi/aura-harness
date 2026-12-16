//! Self-contained packs, never a fetch or push in a workspace. Stage outside
//! the checkout and enforce a separate hard wire cap including history.
use std::{io, path::Path, process::Stdio};
use tokio::{
    fs::File,
    io::{copy, AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::UnixStream,
    process::Command,
};

const MAX_PACK: u64 = 2 * 1024 * 1024 * 1024;

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

async fn staging() -> io::Result<File> {
    Ok(File::from_std(
        tokio::task::spawn_blocking(tempfile::tempfile).await??,
    ))
}

pub(super) async fn send(root: &Path, socket: &mut UnixStream, sha: &str) -> io::Result<()> {
    let mut file = staging().await?;
    let mut child = git(root)
        .args(["pack-objects", "--stdout", "--revs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing stdin"))?;
    input.write_all(format!("{sha}\n").as_bytes()).await?;
    drop(input);
    let out = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing stdout"))?;
    let size = copy(&mut out.take(MAX_PACK + 1), &mut file).await?;
    if size > MAX_PACK || size == 0 || !child.wait().await?.success() {
        return Err(io::Error::other("invalid snapshot pack"));
    }
    file.rewind().await?;
    socket.write_u64(size).await?;
    if copy(&mut file, socket).await? != size {
        return Err(io::Error::other("short snapshot pack"));
    }
    Ok(())
}

async fn index(root: &Path, file: &mut File) -> io::Result<()> {
    file.rewind().await?;
    let input = file.try_clone().await?.into_std().await;
    if !git(root)
        .args(["index-pack", "--stdin", "--strict"])
        .stdin(input)
        .status()
        .await?
        .success()
    {
        return Err(io::Error::other("invalid restore pack"));
    }
    Ok(())
}

pub(super) async fn receive(socket: &mut UnixStream, sha: &str) -> io::Result<File> {
    let size = socket.read_u64().await?;
    let mut file = staging().await?;
    if size == 0 || size > MAX_PACK || copy(&mut socket.take(size), &mut file).await? != size {
        return Err(io::Error::other("invalid restore pack size"));
    }
    // Require the selected commit in the *received* pack. A stale local
    // object, alternate or replacement is never a substitute for delivery.
    let dir = tokio::task::spawn_blocking(tempfile::tempdir).await??;
    let root = dir.path();
    if !git(root)
        .args(["init", "--bare", "--template="])
        .status()
        .await?
        .success()
    {
        return Err(io::Error::other("restore staging unavailable"));
    }
    index(root, &mut file).await?;
    if !git(root)
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .status()
        .await?
        .success()
    {
        return Err(io::Error::other("missing restore commit"));
    }
    Ok(file)
}

pub(super) async fn import(root: &Path, mut file: File) -> io::Result<()> {
    index(root, &mut file).await
}
