//! The blocking file work of uploads, confined to an uploads root.

use super::{UploadError, IO_TIMEOUT, MAX_IN_MEMORY_BYTES};
use aura_core_types::attachments::{is_sanitized, AttachmentRef, UPLOADS_DIR};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the uploads folder's `.gitignore` says: ignore everything here.
const GITIGNORE: &str = "# Uploads attached to messages; never committed.\n*\n";

/// How much of a file a copy holds in memory at a time.
const COPY_STEP: usize = 1024 * 1024;

/// What a copy is given past [`IO_TIMEOUT`] for each MiB it moves: a disk
/// slower than 1 MiB a second is taken for hung.
const PER_MIB: Duration = Duration::from_secs(1);

/// Longest the file work of an upload of `bytes` may take: [`IO_TIMEOUT`]
/// and a second for every MiB, so a file of any size has time to copy and
/// a hung disk still can't stall a turn for good.
pub(super) fn timeout_for(bytes: u64) -> Duration {
    let mib = u32::try_from(bytes / (1024 * 1024)).unwrap_or(u32::MAX);
    IO_TIMEOUT.saturating_add(PER_MIB.saturating_mul(mib))
}

/// Run `work` on the blocking pool under `limit`; `path` names it in the
/// errors.
pub(super) async fn blocking<T, F>(path: &Path, limit: Duration, work: F) -> Result<T, UploadError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, UploadError> + Send + 'static,
{
    let task = tokio::task::spawn_blocking(work);
    match tokio::time::timeout(limit, task).await {
        Ok(Ok(result)) => result,
        Ok(Err(join)) => Err(UploadError::io(path, std::io::Error::other(join))),
        Err(_) => Err(UploadError::TimedOut {
            path: path.to_path_buf(),
        }),
    }
}

/// The canonical uploads folder of `workspace`, created with its
/// `.gitignore`, once it is checked to be inside the workspace.
pub(super) fn workspace_root(workspace: &Path) -> Result<PathBuf, UploadError> {
    let workspace = workspace
        .canonicalize()
        .map_err(|e| UploadError::io(workspace, e))?;
    let mut root = workspace.clone();
    // One component at a time, each checked before the next is made, so
    // a symlinked `.aura` gets nothing created where it leads.
    for component in Path::new(UPLOADS_DIR).components() {
        root.push(component);
        match fs::create_dir(&root) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(UploadError::io(&root, e)),
        }
        let canonical = root.canonicalize().map_err(|e| UploadError::io(&root, e))?;
        if !canonical.starts_with(&workspace) || !canonical.is_dir() {
            return Err(UploadError::Escape { path: root });
        }
        root = canonical;
    }
    let ignore = root.join(".gitignore");
    if ignore.symlink_metadata().is_err() {
        fs::write(&ignore, GITIGNORE).map_err(|e| UploadError::io(&ignore, e))?;
    }
    Ok(root)
}

/// Write `data` to `<root>/<upload id>/<name>` of `reference`, checking
/// that the upload's folder is a real folder right under `root`.
pub(super) fn confined(
    root: &Path,
    reference: &AttachmentRef,
    data: &[u8],
) -> Result<PathBuf, UploadError> {
    confined_as(root, reference, &reference.name, data)
}

/// Write `data` as `file`, a name made from `reference`'s, in
/// `reference`'s folder under `root`, with the checks of [`confined`].
/// `file` is the reference's own name, or a sidecar of it such as its
/// thumbnail ([`thumbnail_name`]).
pub(super) fn confined_as(
    root: &Path,
    reference: &AttachmentRef,
    file: &str,
    data: &[u8],
) -> Result<PathBuf, UploadError> {
    let (path, part) = target(root, reference, file)?;
    fs::write(&part, data).map_err(|e| UploadError::io(&part, e))?;
    put_in_place(&part, path)
}

/// Copy the file at `source` to `<root>/<upload id>/<name>` of
/// `reference`, with the checks of [`confined`], holding [`COPY_STEP`] of
/// it in memory at a time and giving up at `deadline`. Returns where it
/// is and how many bytes were copied. `source` must be a regular file: a
/// device or a pipe has no end to copy to.
pub(super) fn confined_copy(
    root: &Path,
    reference: &AttachmentRef,
    source: &Path,
    deadline: Instant,
) -> Result<(PathBuf, u64), UploadError> {
    let (path, part) = target(root, reference, &reference.name)?;
    let copied = match copy_steps(source, &part, deadline) {
        Ok(copied) => copied,
        Err(error) => {
            // Nothing half-copied is left behind.
            let _ = fs::remove_file(&part);
            return Err(error);
        }
    };
    put_in_place(&part, path).map(|path| (path, copied))
}

/// Where `file` of `reference` goes under `root`, and the temporary name
/// beside it that it is written to first.
fn target(
    root: &Path,
    reference: &AttachmentRef,
    file: &str,
) -> Result<(PathBuf, PathBuf), UploadError> {
    let dir = upload_folder(root, reference)?;
    let part = dir.join(format!(".{file}.part-{}", uuid::Uuid::new_v4().simple()));
    Ok((dir.join(file), part))
}

/// Rename `part` to `path`. A rename replaces whatever is at `path`, a
/// symlink included, rather than writing through it.
fn put_in_place(part: &Path, path: PathBuf) -> Result<PathBuf, UploadError> {
    if let Err(e) = fs::rename(part, &path) {
        let _ = fs::remove_file(part);
        return Err(UploadError::io(&path, e));
    }
    Ok(path)
}

/// Copy the regular file `source` to the new file `dest` in steps of
/// [`COPY_STEP`], stopping with [`UploadError::TimedOut`] at `deadline`.
fn copy_steps(source: &Path, dest: &Path, deadline: Instant) -> Result<u64, UploadError> {
    let mut from = fs::File::open(source).map_err(|e| UploadError::io(source, e))?;
    let meta = from.metadata().map_err(|e| UploadError::io(source, e))?;
    if !meta.is_file() {
        let not_a_file = std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file");
        return Err(UploadError::io(source, not_a_file));
    }
    let mut to = fs::File::create(dest).map_err(|e| UploadError::io(dest, e))?;
    let mut buffer = vec![0_u8; COPY_STEP];
    let mut copied = 0_u64;
    loop {
        let read = from
            .read(&mut buffer)
            .map_err(|e| UploadError::io(source, e))?;
        if read == 0 {
            break;
        }
        to.write_all(&buffer[..read])
            .map_err(|e| UploadError::io(dest, e))?;
        copied += read as u64;
        if Instant::now() >= deadline {
            return Err(UploadError::TimedOut {
                path: source.to_path_buf(),
            });
        }
    }
    to.flush().map_err(|e| UploadError::io(dest, e))?;
    Ok(copied)
}

/// The name of the thumbnail kept beside the attachment named `name`:
/// `.<name>.thumb.png`. It starts with a dot, which no sanitized name
/// does, so it never stands for an attachment.
pub(super) fn thumbnail_name(name: &str) -> String {
    format!(".{name}.thumb.png")
}

/// `reference`'s folder under `root`, both created if needed, once the
/// reference's name is checked to be plain and the folder to be a real
/// folder right under `root`.
pub(super) fn upload_folder(
    root: &Path,
    reference: &AttachmentRef,
) -> Result<PathBuf, UploadError> {
    if !is_sanitized(&reference.name) {
        return Err(UploadError::BadName {
            name: reference.name.clone(),
        });
    }
    fs::create_dir_all(root).map_err(|e| UploadError::io(root, e))?;
    let root = root.canonicalize().map_err(|e| UploadError::io(root, e))?;
    upload_dir(&root, reference)
}

/// The upload's folder under the canonical `root`, created if needed and
/// refused when it is a symlink or resolves elsewhere.
fn upload_dir(root: &Path, reference: &AttachmentRef) -> Result<PathBuf, UploadError> {
    let dir = root.join(reference.upload_id.as_str());
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(UploadError::io(&dir, e)),
    }
    let meta = dir
        .symlink_metadata()
        .map_err(|e| UploadError::io(&dir, e))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(UploadError::Escape { path: dir });
    }
    let canonical = dir.canonicalize().map_err(|e| UploadError::io(&dir, e))?;
    if canonical.parent() != Some(root) {
        return Err(UploadError::Escape { path: dir });
    }
    Ok(canonical)
}

/// The bytes of `path`, whole in memory: refused for a file over
/// [`MAX_IN_MEMORY_BYTES`], which is handled as a file instead.
pub(super) fn read_bounded(path: &Path) -> Result<Vec<u8>, UploadError> {
    let file = fs::File::open(path).map_err(|e| UploadError::io(path, e))?;
    let mut data = Vec::new();
    file.take(MAX_IN_MEMORY_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| UploadError::io(path, e))?;
    if data.len() as u64 > MAX_IN_MEMORY_BYTES {
        return Err(UploadError::TooLarge {
            path: path.to_path_buf(),
        });
    }
    Ok(data)
}

/// The SHA-256 of the file at `path`, in lowercase hex, and its size,
/// read in steps of [`COPY_STEP`] until `deadline`.
pub(super) fn sha256_of(path: &Path, deadline: Instant) -> Result<(String, u64), UploadError> {
    use sha2::{Digest as _, Sha256};
    let mut file = fs::File::open(path).map_err(|e| UploadError::io(path, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; COPY_STEP];
    let mut bytes = 0_u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| UploadError::io(path, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
        if Instant::now() >= deadline {
            return Err(UploadError::TimedOut {
                path: path.to_path_buf(),
            });
        }
    }
    let digest: String = (hasher.finalize().iter())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((digest, bytes))
}
