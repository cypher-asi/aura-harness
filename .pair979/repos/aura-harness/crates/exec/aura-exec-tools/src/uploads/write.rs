//! The blocking file work of uploads, confined to an uploads root.

use super::{UploadError, IO_TIMEOUT, MAX_READ_BYTES};
use aura_core_types::attachments::{is_sanitized, AttachmentRef, UPLOADS_DIR};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// What the uploads folder's `.gitignore` says: ignore everything here.
const GITIGNORE: &str = "# Uploads attached to messages; never committed.\n*\n";

/// Run `work` on the blocking pool under [`IO_TIMEOUT`]; `path` names it
/// in the errors.
pub(super) async fn blocking<T, F>(path: &Path, work: F) -> Result<T, UploadError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, UploadError> + Send + 'static,
{
    let task = tokio::task::spawn_blocking(work);
    match tokio::time::timeout(IO_TIMEOUT, task).await {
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
    if !is_sanitized(&reference.name) {
        return Err(UploadError::BadName {
            name: reference.name.clone(),
        });
    }
    fs::create_dir_all(root).map_err(|e| UploadError::io(root, e))?;
    let root = root.canonicalize().map_err(|e| UploadError::io(root, e))?;
    let dir = upload_dir(&root, reference)?;
    let path = dir.join(file);
    let part = dir.join(format!(".{file}.part-{}", uuid::Uuid::new_v4().simple()));
    fs::write(&part, data).map_err(|e| UploadError::io(&part, e))?;
    // A rename replaces whatever is at `path`, a symlink included, rather
    // than writing through it.
    if let Err(e) = fs::rename(&part, &path) {
        let _ = fs::remove_file(&part);
        return Err(UploadError::io(&path, e));
    }
    Ok(path)
}

/// The name of the thumbnail kept beside the attachment named `name`:
/// `.<name>.thumb.png`. It starts with a dot, which no sanitized name
/// does, so it never stands for an attachment.
pub(super) fn thumbnail_name(name: &str) -> String {
    format!(".{name}.thumb.png")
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

/// The bytes of `path`, refusing a file bigger than any attachment.
pub(super) fn read_bounded(path: &Path) -> Result<Vec<u8>, UploadError> {
    let file = fs::File::open(path).map_err(|e| UploadError::io(path, e))?;
    let mut data = Vec::new();
    file.take(MAX_READ_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| UploadError::io(path, e))?;
    if data.len() as u64 > MAX_READ_BYTES {
        return Err(UploadError::TooLarge {
            path: path.to_path_buf(),
        });
    }
    Ok(data)
}
