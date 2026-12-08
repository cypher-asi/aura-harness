//! Linux owner authentication. No trust input comes from a tool or the environment.
use super::XyoloGrant;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{UnparsedPublicKey, ED25519},
};
use rustix::{
    event::{poll, PollFd, PollFlags},
    fs::{fstat, open, openat, FileType, Mode, OFlags},
    process::{geteuid, getpgrp, getuid},
    termios::{tcgetattr, tcgetpgrp, tcsetattr, LocalModes, OptionalActions},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

const DIR: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

// Only called with single, internally selected components. Check each opened
// inode before using it as a lookup anchor; never stat then reopen a pathname.
fn protected_line(mut dir: OwnedFd, dirs: &[&str], name: &str, owner: u32) -> io::Result<String> {
    let check = |fd: &OwnedFd, kind| -> io::Result<()> {
        let st = fstat(fd)?;
        if st.st_uid != owner
            || st.st_mode & 0o022 != 0
            || FileType::from_raw_mode(st.st_mode) != kind
            || (kind == FileType::RegularFile && st.st_nlink != 1)
        {
            return Err(denied());
        }
        Ok(())
    };
    check(&dir, FileType::Directory)?;
    for component in dirs {
        dir = openat(&dir, *component, DIR, Mode::empty())?;
        check(&dir, FileType::Directory)?;
    }
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
        Mode::empty(),
    )?;
    check(&fd, FileType::RegularFile)?;
    let mut line = String::new();
    File::from(fd).take(65).read_to_string(&mut line)?;
    if line.len() > 64 {
        return Err(denied());
    }
    if line.ends_with('\n') {
        line.pop();
    }
    Ok(line)
}

fn workspace_for(root: &Path, workspace: &Path) -> io::Result<PathBuf> {
    let workspace = workspace.canonicalize()?;
    if !workspace.is_dir() || root.starts_with(&workspace) || workspace.starts_with(root) {
        return Err(denied());
    }
    Ok(workspace)
}

fn printable(path: &Path) -> io::Result<&str> {
    path.to_str()
        .filter(|s| s.len() <= 4096 && s.bytes().all(|b| (b' '..=b'~').contains(&b)))
        .ok_or_else(denied)
}

fn challenge(uid: u32, machine: &str, root: &Path, workspace: &Path) -> io::Result<String> {
    if machine.len() != 32
        || !machine
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || machine.bytes().all(|b| b == b'0')
    {
        return Err(denied());
    }
    let mut nonce = [0; 32];
    SystemRandom::new().fill(&mut nonce).map_err(|_| denied())?;
    Ok(serde_json::json!({
        "purpose": "aura-xyolo-one-run-v1",
        "nonce": STANDARD.encode(nonce),
        "machine_id": machine,
        "uid": uid,
        "root": printable(root)?,
        "workspace": printable(workspace)?,
    })
    .to_string())
}

fn decoded<const N: usize>(text: &[u8]) -> io::Result<[u8; N]> {
    STANDARD
        .decode(text)
        .map_err(|_| denied())?
        .try_into()
        .map_err(|_| denied())
}

fn verify(key: &[u8; 32], message: &str, response: &[u8]) -> io::Result<()> {
    let signature = decoded::<64>(response)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message.as_bytes(), &signature)
        .map_err(|_| denied())
}

fn response(mut tty: &File, deadline: Instant) -> io::Result<[u8; 88]> {
    let mut line = [0; 89]; // 88 padded base64 bytes and LF
    let mut used = 0;
    loop {
        let timeout = deadline
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?
            .try_into()
            .map_err(|_| denied())?;
        if poll(&mut [PollFd::new(tty, PollFlags::IN)], Some(&timeout))? == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let n = tty.read(&mut line[used..])?;
        used += n;
        if used == line.len() && line[88] == b'\n' && Instant::now() < deadline {
            return line[..88].try_into().map_err(|_| denied());
        }
        if n == 0 || used == line.len() || line[..used].contains(&b'\n') {
            return Err(denied());
        }
    }
}

fn exchange(message: &str, key: &[u8; 32]) -> io::Result<()> {
    let tty = File::from(open(
        "/dev/tty",
        OFlags::RDWR | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )?);
    if tcgetpgrp(&tty)? != getpgrp() {
        return Err(denied());
    }
    let saved = tcgetattr(&tty)?;
    let mut quiet = saved.clone();
    quiet.local_modes.remove(LocalModes::ECHO);
    tcsetattr(&tty, OptionalActions::Now, &quiet)?;
    let result = (|| {
        let deadline = Instant::now() + Duration::from_secs(120);
        writeln!(&tty, "\nReview and sign this exact JSON line (no newline) for ONE XYOLO run:\n{message}\nPaste standard base64 Ed25519 signature and press Enter:")?;
        verify(key, message, &response(&tty, deadline)?)
    })();
    tcsetattr(&tty, OptionalActions::Now, &saved)?;
    result
}

fn runner_uid(real: u32, effective: u32) -> io::Result<u32> {
    if effective == 0 || real != effective {
        return Err(denied());
    }
    Ok(effective)
}

pub(super) fn authorize(root: &Path, workspace: &Path) -> io::Result<XyoloGrant> {
    let uid = runner_uid(getuid().as_raw(), geteuid().as_raw())?;
    let grant = XyoloGrant::acquire_at_startup(root)?;
    let workspace = workspace_for(root, workspace)?;
    let anchor = || open("/", DIR, Mode::empty());
    let machine = protected_line(anchor()?, &["etc"], "machine-id", 0)?;
    let key = protected_line(
        anchor()?,
        &["etc", "aura", "xyolo"],
        &format!("{uid}.pub"),
        0,
    )?;
    exchange(
        &challenge(uid, &machine, root, &workspace)?,
        &decoded(key.as_bytes())?,
    )?;
    Ok(grant)
}

#[cfg(test)]
mod tests;
