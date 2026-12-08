//! Explicit offline recovery; never invoked by task loading or repository sync.

use crate::event_loop::tasks::{safe_id, writable_task_record_dir, TaskRecord, TASKS_DIR};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// The exact paths affected by this recovery (also returned by preview).
#[derive(Debug, PartialEq, Eq)]
pub struct TaskRepair {
    /// Record in the checkout to restore or remove.
    pub legacy: PathBuf,
    /// Read-only copy of the exact legacy bytes.
    pub archive: PathBuf,
    /// Writable record; an existing valid record is retained as-is.
    pub active: PathBuf,
    /// Whether recovery restores the HEAD blob instead of removing an untracked file.
    pub tracked: bool,
}

fn require(ok: bool, why: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(why))
    }
}

// Check the spelling before canonicalization, including missing output ancestors.
fn no_links(path: &Path) -> io::Result<()> {
    require(
        !path.components().any(|c| c == Component::ParentDir),
        "parent traversal is not supported",
    )?;
    // A trailing slash or `/.` makes lstat follow the final symlink. Strip
    // those lexically, without resolving any component through the filesystem.
    let normalized: PathBuf = path.components().collect();
    for p in normalized.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(p) {
            Ok(m) => require(!m.is_symlink(), "symlink in recovery path")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    require(
        matches!(
            args,
            ["rev-parse" | "ls-files" | "ls-tree" | "check-attr", ..]
                | ["cat-file", "blob", _]
                | ["config", "--default", "false", "--get", "core.autocrlf"]
        ),
        "unsupported recovery inspection",
    )?;
    let mut cmd = Command::new("git");
    // Never inspect a caller-selected alternate index, worktree or object store.
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    let out = cmd
        .current_dir(root)
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "--no-optional-locks",
            "--literal-pathspecs",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .output()?;
    require(
        out.status.success(),
        &format!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr)),
    )?;
    Ok(out.stdout)
}

// Compare plumbing records rather than trusting a clean status (stat cache,
// assume-unchanged and intent-to-add can all hide important distinctions).
fn check_worktree(root: &Path) -> io::Result<()> {
    require(
        git(root, &["rev-parse", "--is-inside-work-tree"])? == b"true\n",
        "not a worktree",
    )?;
    require(
        git(root, &["rev-parse", "--absolute-git-dir"])?
            == git(&root.join(TASKS_DIR), &["rev-parse", "--absolute-git-dir"])?,
        "nested repository at legacy path",
    )?;
    let lock = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index.lock",
        ],
    )?;
    let lock = std::str::from_utf8(&lock)
        .map_err(io::Error::other)?
        .strip_suffix('\n')
        .ok_or_else(|| io::Error::other("ambiguous index lock path"))?;
    match fs::symlink_metadata(lock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
        Ok(_) => {
            return Err(io::Error::other(
                "Git index lock present; exclusive access required",
            ));
        }
    }
    Ok(())
}

fn restore_bytes(root: &Path, rel: &str) -> io::Result<Option<Vec<u8>>> {
    check_worktree(root)?;
    check_ancestors(root)?;
    let tree = git(root, &["ls-tree", "-z", "HEAD", "--", rel])?;
    let index = git(root, &["ls-files", "--stage", "-z", "--", rel])?;
    if tree.is_empty() && index.is_empty() {
        check_untracked(root, rel)?;
        return Ok(None);
    }
    let oid = tracked_oid(root, rel, &tree, &index)?;
    check_attributes(root, rel)?;
    Ok(Some(git(root, &["cat-file", "blob", &oid])?))
}

fn check_untracked(root: &Path, rel: &str) -> io::Result<()> {
    require(
        git(root, &["ls-files", "--others", "-z", "--", rel])? == format!("{rel}\0").as_bytes(),
        "not an exact untracked file",
    )?;
    require(
        git(root, &["ls-files", "--killed", "-z", "--", rel])?.is_empty(),
        "index path conflict",
    )?;
    Ok(())
}

fn check_ancestors(root: &Path) -> io::Result<()> {
    // Include workspace ancestors when the workspace is below the repo root.
    let output = git(root, &["rev-parse", "--show-toplevel"])?;
    let top = std::str::from_utf8(&output)
        .map_err(io::Error::other)?
        .strip_suffix('\n')
        .ok_or_else(|| io::Error::other("ambiguous Git root"))?;
    let top = Path::new(top).canonicalize()?;
    require(root.starts_with(&top), "workspace is outside Git root")?;
    let top = top.as_path();
    let directory = root.join(TASKS_DIR);
    for path in directory.ancestors().take_while(|path| *path != top) {
        let parent = path
            .strip_prefix(top)
            .map_err(io::Error::other)?
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF8 Git path"))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        let entries = git(top, &["ls-files", "--cached", "-z", "--", &parent])?;
        require(
            !entries.split(|b| *b == 0).any(|p| p == parent.as_bytes()),
            "legacy path ancestor is a file in the index",
        )?;
        let entry = git(top, &["ls-tree", "-z", "HEAD", "--", &parent])?;
        require(
            entry.is_empty() || entry.starts_with(b"040000 tree "),
            "HEAD path conflict",
        )?;
    }
    Ok(())
}

fn tracked_oid(root: &Path, rel: &str, tree: &[u8], index: &[u8]) -> io::Result<String> {
    let tree = std::str::from_utf8(tree).map_err(io::Error::other)?;
    let oid = tree
        .strip_prefix("100644 blob ")
        .and_then(|s| s.strip_suffix(&format!("\t{rel}\0")))
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| io::Error::other("not an ordinary tracked file at HEAD"))?;
    require(
        index == format!("100644 {oid} 0\t{rel}\0").as_bytes(),
        "staged, missing or unmerged index entry",
    )?;
    let debug = git(root, &["ls-files", "--debug", "-z", "--", rel])?;
    require(
        debug.starts_with(format!("{rel}\0").as_bytes()) && debug.ends_with(b"\tflags: 0\n"),
        "nonstandard index flags",
    )?;
    Ok(oid.to_owned())
}

fn check_attributes(root: &Path, rel: &str) -> io::Result<()> {
    // We write the plain blob, never run checkout filters. Decline any path
    // whose checkout form could differ from that blob.
    for attr in [
        "filter",
        "ident",
        "text",
        "crlf",
        "eol",
        "working-tree-encoding",
    ] {
        let value = git(root, &["check-attr", "-z", attr, "--", rel])?;
        require(
            ["unspecified", "unset"]
                .iter()
                .any(|v| value == format!("{rel}\0{attr}\0{v}\0").as_bytes()),
            "checkout conversion attribute present",
        )?;
    }
    require(
        git(
            root,
            &["config", "--default", "false", "--get", "core.autocrlf"],
        )? == b"false\n",
        "checkout conversion enabled",
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
enum Destination<'a> {
    Archive,
    Active(&'a str),
}

fn check_copy(path: &Path, bytes: &[u8], destination: Destination<'_>) -> io::Result<bool> {
    no_links(path)?;
    for ancestor in path.parent().into_iter().flat_map(Path::ancestors) {
        require(
            !ancestor.join(".git").try_exists()?,
            "recovery destination inside checkout",
        )?;
    }
    match fs::symlink_metadata(path) {
        Ok(m) => {
            require(m.is_file(), "recovery destination is not a regular file")?;
            match destination {
                Destination::Archive => require(
                    m.permissions().readonly() && fs::read(path)? == bytes,
                    &format!("conflicting recovery archive: {}", path.display()),
                )?,
                Destination::Active(id) => {
                    let current: TaskRecord =
                        serde_json::from_slice(&fs::read(path)?).map_err(|e| {
                            io::Error::other(format!(
                                "invalid active record {}: {e}",
                                path.display()
                            ))
                        })?;
                    require(current.view.id == id, "active task record id mismatch")?;
                }
            }
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn publish(path: &Path, bytes: &[u8], destination: Destination<'_>) -> io::Result<()> {
    if !check_copy(path, bytes, destination)? {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing parent"))?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(bytes)?;
        if matches!(destination, Destination::Archive) {
            let mut perm = tmp.as_file().metadata()?.permissions();
            perm.set_readonly(true);
            tmp.as_file().set_permissions(perm)?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn sync_publication(report: &TaskRepair) -> io::Result<()> {
    // Include existing copies on retry, and the links for any directories
    // create_dir_all created. Both names live in this one ancestor chain.
    fs::File::open(&report.archive)?.sync_all()?;
    fs::File::open(&report.active)?.sync_all()?;
    for directory in report.archive.ancestors().skip(1) {
        fs::File::open(directory)?.sync_all()?;
    }
    Ok(())
}

fn read_legacy(root: &Path, rel: &str) -> io::Result<(Vec<u8>, fs::Permissions)> {
    let legacy = root.join(rel);
    no_links(&legacy)?;
    let mut dir = root.to_owned();
    for part in Path::new(rel) {
        let mut exact = false;
        for entry in fs::read_dir(&dir)? {
            if entry?.file_name() == part {
                exact = true;
                break;
            }
        }
        require(exact, "legacy path spelling mismatch")?;
        dir.push(part);
    }
    let m = fs::symlink_metadata(&legacy)?;
    require(m.is_file(), "not a regular legacy file")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        require(
            m.permissions().mode() & 0o7111 == 0,
            "legacy task has executable or special mode bits; refusing to discard its file mode",
        )?;
    }
    Ok((fs::read(legacy)?, m.permissions()))
}

fn restore_legacy(
    path: &Path,
    restore: Option<Vec<u8>>,
    bytes: &[u8],
    permissions: fs::Permissions,
) -> io::Result<()> {
    let Some(restore) = restore else {
        return fs::remove_file(path);
    };
    if restore != bytes {
        let mut tmp = tempfile::NamedTempFile::new_in(
            path.parent()
                .ok_or_else(|| io::Error::other("missing parent"))?,
        )?;
        tmp.write_all(&restore)?;
        tmp.as_file().set_permissions(permissions)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn check_directory_aliases(root: &Path, copies: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    // Bind mounts are not symlinks. Compare directory identities before
    // publishing, including existing ancestors of a not-yet-created store.
    let mut source = Vec::new();
    let legacy = root.join(TASKS_DIR);
    for path in legacy.ancestors() {
        let meta = fs::metadata(path)?;
        source.push((meta.dev(), meta.ino()));
        if path == root {
            break;
        }
    }
    for path in copies.ancestors() {
        match fs::metadata(path) {
            Ok(m) => require(
                !source.contains(&(m.dev(), m.ino())),
                "recovery destination aliases a legacy directory",
            )?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn recovery_store(root: &Path) -> io::Result<PathBuf> {
    no_links(
        &aura_config::AuraHome::resolve()
            .map_err(io::Error::other)?
            .path,
    )?;
    let store = writable_task_record_dir(root)?;
    let copies = store.join("originals");
    no_links(&copies)?;
    #[cfg(unix)]
    check_directory_aliases(root, &copies)?;
    for ancestor in store.ancestors() {
        require(
            !ancestor.join("HEAD").try_exists()? || !ancestor.join("objects").try_exists()?,
            "store inside Git metadata",
        )?;
    }
    Ok(store)
}

/// Preview or perform recovery for exactly one legacy record. `apply = true`
/// confirms that the operator has stopped Aura and has exclusive access to
/// the worktree, Git state and Aura home for the duration of this call.
/// Revalidation is defense in depth, not a lock against concurrent writers.
/// The workspace may be a subdirectory of the worktree. Recovery archives the
/// exact legacy bytes. It creates an active record only if none exists; a valid
/// current record for the same ID takes precedence and is never rewritten.
///
/// # Errors
///
/// Returns an error for unsafe paths or file modes, invalid records, conflicting
/// archives, ambiguous Git state (including staged edits), or I/O failure.
/// On failure, already published copies may remain; they are safe to retry.
pub fn migrate_task(workspace: &Path, id: &str, apply: bool) -> io::Result<TaskRepair> {
    require(safe_id(id), "invalid task id")?;
    let workspace = std::env::current_dir()?.join(workspace);
    no_links(&workspace)?;
    let root = workspace.canonicalize()?;
    let store = recovery_store(&root)?;
    let name = format!("{id}.json");
    let rel = format!("{TASKS_DIR}/{name}");
    let legacy = root.join(&rel);
    let read = || read_legacy(&root, &rel);
    let (original, permissions) = read()?;
    let record: TaskRecord = serde_json::from_slice(&original)?;
    require(record.view.id == id, "task record id mismatch")?;
    let restore = restore_bytes(&root, &rel)?;
    let report = TaskRepair {
        active: store.join(name),
        archive: store
            .join("originals")
            .join(format!("{id}-{}.json", blake3::hash(&original).to_hex())),
        tracked: restore.is_some(),
        legacy: legacy.clone(),
    };
    check_copy(&report.archive, &original, Destination::Archive)?;
    check_copy(&report.active, &original, Destination::Active(id))?;
    if apply {
        publish(&report.archive, &original, Destination::Archive)?;
        publish(&report.active, &original, Destination::Active(id))?;
        require(
            recovery_store(&root)? == store
                && check_copy(&report.archive, &original, Destination::Archive)?
                && check_copy(&report.active, &original, Destination::Active(id))?,
            "recovery store changed",
        )?;
        require(
            restore_bytes(&root, &rel)? == restore
                && read()? == (original.clone(), permissions.clone()),
            "task or Git state changed since inspection",
        )?;
        #[cfg(unix)]
        sync_publication(&report)?;
        restore_legacy(&legacy, restore, &original, permissions)?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_parent_file_is_not_an_untracked_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        git(&root, &["init", "-q"]).unwrap();
        fs::create_dir(root.join(".aura")).unwrap();
        let parent = root.join(TASKS_DIR);
        fs::write(&parent, "staged file").unwrap();
        git(&root, &["add", "-f", "--", TASKS_DIR]).unwrap();
        fs::remove_file(&parent).unwrap();
        fs::create_dir(&parent).unwrap();
        let reason = check_ancestors(&root).unwrap_err();
        assert!(reason.to_string().contains("file in the index"), "{reason}");
    }

    #[cfg(unix)]
    #[test]
    fn trailing_dot_does_not_hide_directory_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("alias");
        std::os::unix::fs::symlink(tmp.path(), &link).unwrap();
        assert!(no_links(&link.join(".")).is_err());
    }
}
