use super::*;
use std::path::Path;

/// Run one operation in the caller's trusted, pinned Git worktree.
///
/// # Errors
/// Rejects unsupported systems, unsafe paths, Git policy failures, invalid
/// transfer state and I/O errors. Only a successful Finish confirms delivery.
pub fn execute(root: &Path, request: Request) -> io::Result<Reply> {
    #[cfg(target_os = "linux")]
    {
        linux::execute(root, request)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (root, request);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use rustix::fs::{
        flock, fstat, fstatfs, linkat, mkdirat, openat, openat2, statat, unlinkat, AtFlags,
        FileType, FlockOperation, Mode, OFlags, ResolveFlags, CWD, PROC_SUPER_MAGIC,
    };
    use rustix::io::Errno;
    use sha2::{Digest, Sha256};
    use std::{
        fs::File,
        io::{Read, Seek, SeekFrom, Write},
        os::fd::{AsRawFd, OwnedFd},
        process::Command,
    };

    const BELOW: ResolveFlags = ResolveFlags::BENEATH
        .union(ResolveFlags::NO_SYMLINKS)
        .union(ResolveFlags::NO_XDEV);
    const DIR: OFlags = OFlags::DIRECTORY.union(OFlags::CLOEXEC);
    const PRIVATE: Mode = Mode::RUSR.union(Mode::WUSR);

    fn denied() -> io::Error {
        io::ErrorKind::PermissionDenied.into()
    }

    // Check the raw spelling, not Path::components (which normalizes aliases).
    fn validate(path: &str) -> io::Result<()> {
        for name in path.split('/') {
            let lower = name.to_ascii_lowercase();
            if name.is_empty()
                || name.starts_with('.')
                || name.trim() != name
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" _.-".contains(&b))
                || sensitive(&lower)
            {
                return Err(denied());
            }
        }
        Ok(())
    }

    fn sensitive(lower: &str) -> bool {
        [
            "credential",
            "secret",
            "token",
            "password",
            "passwd",
            "privatekey",
            "private_key",
            "private-key",
            "id_rsa",
            "id_dsa",
            "id_ecdsa",
            "id_ed25519",
            "kubeconfig",
            "keystore",
            "api_key",
            "api-key",
            "apikey",
        ]
        .iter()
        .any(|s| lower.contains(s))
            || lower.split('.').any(|s| {
                matches!(
                    s,
                    "env"
                        | "netrc"
                        | "pem"
                        | "key"
                        | "p12"
                        | "pfx"
                        | "jks"
                        | "ppk"
                        | "gpg"
                        | "kdbx"
                        | "crt"
                        | "cer"
                        | "ssh"
                        | "authorized_keys"
                )
            })
    }

    // Pin cwd, don't discover a repository above root, and don't inherit Git
    // overrides (especially an alternate index) or run a configured fsmonitor.
    fn policy(root: &OwnedFd, path: &str, stage: Option<&str>) -> io::Result<()> {
        let git = || {
            let mut cmd = Command::new("/usr/bin/git");
            cmd.current_dir(format!("/proc/self/fd/{}", root.as_raw_fd()))
                .env_clear()
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_OPTIONAL_LOCKS", "0")
                .args([
                    "--git-dir=.git",
                    "--work-tree=.",
                    "-c",
                    "core.fsmonitor=false",
                ]);
            cmd
        };
        // Include missing-but-indexed destinations and the reserved internal
        // scratch name. Only the explicitly selected path is an asset.
        let tracked = git()
            .args(["ls-files", "--cached", "-z", "--", path])
            .args(stage)
            .output()?;
        if !tracked.status.success() || !tracked.stdout.is_empty() {
            return Err(denied());
        }
        if let Some(part) = stage {
            if !git()
                .args(["check-ignore", "-q", "--", part])
                .output()?
                .status
                .success()
            {
                return Err(denied());
            }
        }
        let ignored = git().args(["check-ignore", "--", path]).output()?;
        if !ignored.status.success() || ignored.stdout != format!("{path}\n").as_bytes() {
            return Err(denied());
        }
        Ok(())
    }

    fn parent(root: &OwnedFd, path: &str, create: bool) -> io::Result<OwnedFd> {
        let mut dir = openat2(root, ".", DIR, Mode::empty(), BELOW)?;
        let mut components = path.split('/');
        components.next_back();
        for component in components {
            let open = || openat2(&dir, component, DIR, Mode::empty(), BELOW);
            dir = match open() {
                Err(Errno::NOENT) if create => {
                    mkdirat(&dir, component, Mode::RWXU)?;
                    open()?
                }
                result => result?,
            };
            if !matches!(
                statat(&dir, ".git", AtFlags::SYMLINK_NOFOLLOW),
                Err(Errno::NOENT)
            ) {
                return Err(denied());
            }
        }
        Ok(dir)
    }

    fn proc_fds() -> io::Result<OwnedFd> {
        let fd = openat(CWD, "/proc/self/fd", DIR | OFlags::PATH, Mode::empty())?;
        if fstatfs(&fd)?.f_type != PROC_SUPER_MAGIC {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(fd)
    }

    // O_PATH first: even opening a device to find its type can have side effects.
    fn regular(dir: &OwnedFd, name: &str, stage: bool) -> io::Result<Option<File>> {
        let pin = match openat2(
            dir,
            name,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            BELOW,
        ) {
            Err(Errno::NOENT) => return Ok(None),
            result => result?,
        };
        let st = fstat(&pin)?;
        if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile
            || st.st_nlink != 1
            || (stage
                && (st.st_uid != rustix::process::geteuid().as_raw()
                    || st.st_mode & 0o7777 != 0o600))
        {
            return Err(denied());
        }
        let access = if stage { OFlags::RDWR } else { OFlags::RDONLY };
        let fd = openat(
            proc_fds()?,
            pin.as_raw_fd().to_string(),
            access | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        Ok(Some(File::from(fd)))
    }

    fn measure(path: &str, file: &File, mut copy: impl Write) -> io::Result<Asset> {
        let size = file.metadata()?.len();
        if size > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut hash = Sha256::new();
        let mut reader = file.take(size);
        let mut buffer = vec![0; 64 * 1024];
        while reader.limit() != 0 {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            hash.update(&buffer[..n]);
            copy.write_all(&buffer[..n])?;
        }
        if file.metadata()?.len() != size || fstat(file)?.st_nlink != 1 {
            return Err(denied());
        }
        Ok(Asset {
            path: path.to_owned(),
            size,
            sha256: format!("{:x}", hash.finalize()),
        })
    }

    fn confirm(dir: &OwnedFd, name: &str, expected: &Asset) -> io::Result<Option<Asset>> {
        let Some(file) = regular(dir, name, false)? else {
            return Ok(None);
        };
        if file.metadata()?.len() == expected.size {
            let actual = measure(&expected.path, &file, io::sink())?;
            if actual == *expected {
                return Ok(Some(actual));
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn install(
        dir: &OwnedFd,
        name: &str,
        part: &str,
        stage: &File,
        expected: &Asset,
    ) -> io::Result<Reply> {
        // Publish the exact bytes hashed, never a potentially substituted name.
        let tmp = File::from(openat(
            dir,
            ".",
            OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC,
            PRIVATE,
        )?);
        if measure(&expected.path, stage, &tmp)? != *expected {
            unlinkat(dir, part, AtFlags::empty())?;
            return Err(io::Error::other(
                "asset digest mismatch; restart with Begin",
            ));
        }
        tmp.sync_all()?;
        match linkat(
            proc_fds()?,
            tmp.as_raw_fd().to_string(),
            dir,
            name,
            AtFlags::SYMLINK_FOLLOW,
        ) {
            Ok(()) | Err(Errno::EXIST) => (),
            Err(e) => return Err(e.into()),
        }
        let file = confirm(dir, name, expected)?.ok_or(io::ErrorKind::NotFound)?;
        unlinkat(dir, part, AtFlags::empty())?;
        Ok(Reply::Identity { file })
    }

    pub(super) fn execute(root: &Path, request: Request) -> io::Result<Reply> {
        let root = openat2(CWD, root, DIR, Mode::empty(), ResolveFlags::NO_SYMLINKS)?;
        proc_fds()?;
        match request {
            Request::Inspect { path } => read(&root, &path, None),
            Request::Read { path, offset } => read(&root, &path, Some(offset)),
            Request::Begin { file } => receive(&root, &file, Operation::Begin),
            Request::Append { file, offset, data } => receive(
                &root,
                &file,
                Operation::Append {
                    offset,
                    data: &data,
                },
            ),
            Request::Finish { file } => receive(&root, &file, Operation::Finish),
        }
    }

    fn read(root: &OwnedFd, path: &str, offset: Option<u64>) -> io::Result<Reply> {
        validate(path)?;
        let name = path.rsplit('/').next().ok_or_else(denied)?;
        let dir = parent(root, path, false)?;
        policy(root, path, None)?;
        let mut file = regular(&dir, name, false)?.ok_or(io::ErrorKind::NotFound)?;
        if let Some(offset) = offset {
            let size = file.metadata()?.len();
            if offset > size || size > MAX_BYTES {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            file.seek(SeekFrom::Start(offset))?;
            let mut bytes = Vec::new();
            file.take(PART as u64).read_to_end(&mut bytes)?;
            return Ok(Reply::Part {
                data: encode(&bytes),
            });
        }
        Ok(Reply::Identity {
            file: measure(path, &file, io::sink())?,
        })
    }

    #[derive(Copy, Clone)]
    enum Operation<'a> {
        Begin,
        Append { offset: u64, data: &'a str },
        Finish,
    }

    fn staging_name(expected: &Asset, name: &str) -> io::Result<String> {
        if expected.size > MAX_BYTES
            || expected.sha256.len() != 64
            || !expected
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = &expected.path;
        let id = Sha256::digest(format!("{path}\0{}\0{}", expected.size, expected.sha256));
        // Retain the suffix for patterns like *.bin. Require an ignored
        // sibling too: an interrupted pull must never enter a checkpoint.
        let ext = name.rsplit_once('.').map_or("part", |(_, suffix)| suffix);
        Ok(format!(".aura-{id:x}.part.{ext}"))
    }

    fn open_stage(dir: &OwnedFd, part: &str, begin: bool) -> io::Result<File> {
        Ok(match regular(dir, part, true)? {
            Some(file) => file,
            None if begin => File::from(openat2(
                dir,
                part,
                OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::CLOEXEC,
                PRIVATE,
                BELOW,
            )?),
            None => return Err(io::ErrorKind::NotFound.into()),
        })
    }

    fn receive(root: &OwnedFd, expected: &Asset, request: Operation<'_>) -> io::Result<Reply> {
        validate(&expected.path)?;
        let path = &expected.path;
        let (prefix, name) = path.split_at(path.rfind('/').map_or(0, |i| i + 1));
        // Serialize offset checks and publication across cooperating processes.
        flock(root, FlockOperation::LockExclusive)?;
        let part = staging_name(expected, name)?;
        policy(root, path, Some(&format!("{prefix}{part}")))?;
        let begin = matches!(request, Operation::Begin);
        let dir = parent(root, path, begin)?;
        if let Some(file) = confirm(&dir, name, expected)? {
            return match request {
                Operation::Begin => Ok(Reply::Offset { offset: file.size }),
                Operation::Finish => Ok(Reply::Identity { file }),
                _ => Err(io::ErrorKind::AlreadyExists.into()),
            };
        }
        let mut stage = open_stage(&dir, &part, begin)?;
        let len = stage.metadata()?.len();
        match request {
            Operation::Begin => {
                if len > expected.size
                    || (len == expected.size && measure(path, &stage, io::sink())? != *expected)
                {
                    stage.set_len(0)?;
                    return Ok(Reply::Offset { offset: 0 });
                }
                Ok(Reply::Offset { offset: len })
            }
            Operation::Append { offset, data } if offset == len => {
                let bytes = decode(data)?;
                if len > expected.size || bytes.len() as u64 > expected.size - len {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                stage.seek(SeekFrom::Start(len))?;
                stage.write_all(&bytes)?;
                Ok(Reply::Offset {
                    offset: len + bytes.len() as u64,
                })
            }
            Operation::Finish if len == expected.size => {
                install(&dir, name, &part, &stage, expected)
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
