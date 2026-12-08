//! File-only capability, deliberately independent of command and approval policy.

use std::{io, path::Path};

#[cfg(target_os = "linux")]
mod auth;
mod tools;

/// Pin a private exchange directory and authorize one run via the controlling terminal.
/// Requires a Linux account dedicated to one owner. A trusted administrator delegates
/// signing authority for this machine and UID by installing the owner's Ed25519 public
/// key (standard padded base64 of the raw 32 bytes) in `/etc/aura/xyolo/<uid>.pub`.
/// Keep the mount namespace trusted and exclude bind-mount aliases of the exchange root.
///
/// The owner reviews the placement, UID and both paths on the controlling terminal,
/// signs the exact JSON line (no trailing newline) externally using pure Ed25519,
/// and returns standard padded base64 of the raw 64-byte signature. Never provision
/// the signing secret to the runner or its agents.
pub fn xyolo_authorize(root: &Path, workspace: &Path) -> io::Result<XyoloGrant> {
    #[cfg(target_os = "linux")]
    {
        auth::authorize(root, workspace)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (root, workspace);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// One pinned exchange directory. No operation returns a path or descriptor.
pub struct XyoloGrant {
    #[cfg(target_os = "linux")]
    root: std::os::fd::OwnedFd,
    #[cfg(not(target_os = "linux"))]
    _uninhabited: std::convert::Infallible,
}

impl XyoloGrant {
    /// Per-file and per-call size limit in bytes.
    pub const MAX_BYTES: usize = 1024 * 1024;

    /// For trusted runner startup ONLY. Never derive `root` from a tool call,
    /// repository configuration, approval level, or other agent-controlled data.
    /// Provision an absolute path `<private parent>/aura-xyolo` outside all
    /// workspace, scratch and command-accessible roots. Both directories must
    /// be owned by the runner's effective uid and mode 0700. Keep the parent,
    /// its selection, and the mount namespace under trusted administration.
    /// The exchange directory must not itself be a mount point.
    #[cfg(target_os = "linux")]
    fn acquire_at_startup(root: &Path) -> io::Result<Self> {
        linux::acquire(root)
    }

    /// Read one single-link regular file. Names start with an ASCII letter or
    /// digit and contain only ASCII letters, digits, dot, underscore or hyphen.
    pub fn read_file(&self, name: &str) -> io::Result<Vec<u8>> {
        #[cfg(target_os = "linux")]
        {
            linux::read(self, name)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = name;
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Publish a new 0600 file (subject to umask). Never replace an entry or
    /// modify an existing inode. An error leaves no partial destination file.
    pub fn create_file(&self, name: &str, data: &[u8]) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            linux::create(self, name, data)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (name, data);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use rustix::fs::{
        fstat, fstatfs, linkat, openat, openat2, AtFlags, FileType, Mode, OFlags, ResolveFlags,
        CWD, PROC_SUPER_MAGIC,
    };
    use std::{
        fs::File,
        io::{Read, Write},
        os::fd::{AsFd, AsRawFd, OwnedFd},
    };

    const BELOW: ResolveFlags = ResolveFlags::BENEATH
        .union(ResolveFlags::NO_SYMLINKS)
        .union(ResolveFlags::NO_XDEV);
    const DIR: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

    fn require_private(fd: impl AsFd) -> io::Result<()> {
        let st = fstat(fd)?;
        if st.st_uid != rustix::process::geteuid().as_raw() || st.st_mode & 0o7777 != 0o700 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    pub(super) fn acquire(path: &Path) -> io::Result<XyoloGrant> {
        let text = path.as_os_str().as_encoded_bytes();
        if !path.is_absolute()
            || !text.ends_with(b"/aura-xyolo")
            || text[1..]
                .split(|&b| b == b'/')
                .any(|p| p.is_empty() || p == b"." || p == b"..")
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if parent == Path::new("/") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = openat2(CWD, parent, DIR, Mode::empty(), ResolveFlags::NO_SYMLINKS)?;
        require_private(&dir)?;
        let root = openat2(&dir, "aura-xyolo", DIR, Mode::empty(), BELOW)?;
        require_private(&root)?;
        Ok(XyoloGrant { root })
    }

    fn check_name(name: &str) -> io::Result<()> {
        let bytes = name.as_bytes();
        if bytes.len() > 255
            || !bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            || !bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    // Reopen/link only via the real procfs table of our own live descriptors.
    // In particular, a missing procfs must not turn these into ordinary paths.
    fn proc_fds() -> io::Result<OwnedFd> {
        // `self` is resolved by procfs, even across PID namespaces.
        let fd = openat(CWD, "/proc/self/fd", DIR, Mode::empty())?;
        if fstatfs(&fd)?.f_type != PROC_SUPER_MAGIC {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(fd)
    }

    pub(super) fn read(grant: &XyoloGrant, name: &str) -> io::Result<Vec<u8>> {
        check_name(name)?;
        // O_PATH lets us inspect FIFOs and devices without activating them.
        let pin = openat2(
            &grant.root,
            name,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            BELOW,
        )?;
        let st = fstat(&pin)?;
        if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile || st.st_nlink != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if usize::try_from(st.st_size).map_or(true, |n| n > XyoloGrant::MAX_BYTES) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let file = File::from(openat(
            proc_fds()?,
            pin.as_raw_fd().to_string(),
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let mut bytes = Vec::new();
        file.take(XyoloGrant::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > XyoloGrant::MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    pub(super) fn create(grant: &XyoloGrant, name: &str, data: &[u8]) -> io::Result<()> {
        check_name(name)?;
        if data.len() > XyoloGrant::MAX_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // No visible name while writing: no link/rename race or cleanup by path.
        let mut file = File::from(openat(
            &grant.root,
            ".",
            OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        file.write_all(data)?;
        linkat(
            proc_fds()?,
            file.as_raw_fd().to_string(),
            &grant.root,
            name,
            AtFlags::SYMLINK_FOLLOW,
        )?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
