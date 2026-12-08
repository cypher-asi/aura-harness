//! Explicit offline recovery; never invoked by task loading or repository sync.

use crate::event_loop::tasks::{local_dir, safe_id, TaskRecord, TASKS_DIR};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// The exact paths affected by this recovery (also returned by preview).
#[derive(Debug, PartialEq, Eq)]
pub struct TaskRepair {
    pub legacy: PathBuf,
    pub archive: PathBuf,
    pub active: PathBuf,
    pub tracked: bool,
}

fn require(ok: bool, why: &str) -> io::Result<()> {
    if ok { Ok(()) } else { Err(io::Error::other(why)) }
}

// Check the spelling before canonicalization, including missing output ancestors.
fn no_links(path: &Path) -> io::Result<()> {
    require(!path.components().any(|c| c == Component::ParentDir), "parent traversal is not supported")?;
    for p in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(p) {
            Ok(m) => require(!m.is_symlink(), "symlink in recovery path")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    // Never inspect a caller-selected alternate index, worktree or object store.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") { cmd.env_remove(key); }
    }
    let out = cmd.current_dir(root).env("GIT_NO_LAZY_FETCH", "1")
        .args(["--no-optional-locks", "--literal-pathspecs", "--no-replace-objects", "-c", "core.fsmonitor=false"])
        .args(args).output()?;
    require(out.status.success(), &format!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr)))?;
    Ok(out.stdout)
}

// Compare plumbing records rather than trusting a clean status (stat cache,
// assume-unchanged and intent-to-add can all hide important distinctions).
fn restore_bytes(root: &Path, rel: &str) -> io::Result<Option<Vec<u8>>> {
    require(git(root, &["rev-parse", "--is-inside-work-tree"])? == b"true\n", "not a worktree")?;
    require(git(root, &["rev-parse", "--absolute-git-dir"])? == git(&root.join(TASKS_DIR), &["rev-parse", "--absolute-git-dir"])?, "nested repository at legacy path")?;
    let lock = git(root, &["rev-parse", "--path-format=absolute", "--git-path", "index.lock"])?;
    let lock = std::str::from_utf8(&lock).map_err(io::Error::other)?.strip_suffix('\n').ok_or_else(|| io::Error::other("ambiguous index lock path"))?;
    match fs::symlink_metadata(lock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
        Ok(_) => return Err(io::Error::other("Git index lock present; exclusive access required")),
    }
    let tree = git(root, &["ls-tree", "-z", "HEAD", "--", rel])?;
    let index = git(root, &["ls-files", "--stage", "-z", "--", rel])?;
    if tree.is_empty() && index.is_empty() {
        require(git(root, &["ls-files", "--others", "-z", "--", rel])? == format!("{rel}\0").as_bytes(), "not an exact untracked file")?;
        require(git(root, &["ls-files", "--killed", "-z", "--", rel])?.is_empty(), "index path conflict")?;
        for parent in [".aura", TASKS_DIR] {
            let entry = git(root, &["ls-tree", "-z", "HEAD", "--", parent])?;
            require(entry.is_empty() || entry.starts_with(b"040000 tree "), "HEAD path conflict")?;
        }
        return Ok(None);
    }
    let tree = std::str::from_utf8(&tree).map_err(io::Error::other)?;
    let oid = tree.strip_prefix("100644 blob ").and_then(|s| s.strip_suffix(&format!("\t{rel}\0")))
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| io::Error::other("not an ordinary tracked file at HEAD"))?;
    require(index == format!("100644 {oid} 0\t{rel}\0").as_bytes(), "staged, missing or unmerged index entry")?;
    let debug = git(root, &["ls-files", "--debug", "-z", "--", rel])?;
    require(debug.starts_with(format!("{rel}\0").as_bytes()) && debug.ends_with(b"\tflags: 0\n"), "nonstandard index flags")?;
    // We write the plain blob, never run checkout filters. Decline any path
    // whose checkout form could differ from that blob.
    for attr in ["filter", "ident", "text", "crlf", "eol", "working-tree-encoding"] {
        let value = git(root, &["check-attr", "-z", attr, "--", rel])?;
        require(["unspecified", "unset"].iter().any(|v| value == format!("{rel}\0{attr}\0{v}\0").as_bytes()), "checkout conversion attribute present")?;
    }
    require(git(root, &["config", "--default", "false", "--get", "core.autocrlf"])? == b"false\n", "checkout conversion enabled")?;
    Ok(Some(git(root, &["cat-file", "blob", oid])?))
}

fn check_copy(path: &Path, bytes: &[u8], archive: bool) -> io::Result<bool> {
    no_links(path)?;
    for ancestor in path.parent().into_iter().flat_map(Path::ancestors) {
        require(!ancestor.join(".git").try_exists()?, "recovery destination inside checkout")?;
    }
    match fs::symlink_metadata(path) {
        Ok(m) => {
            require(m.is_file() && (!archive || m.permissions().readonly()) && fs::read(path)? == bytes, &format!("conflicting recovery copy: {}", path.display()))?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn publish(path: &Path, bytes: &[u8], archive: bool) -> io::Result<()> {
    if !check_copy(path, bytes, archive)? {
        let parent = path.parent().ok_or_else(|| io::Error::other("missing parent"))?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(bytes)?;
        if archive {
            let mut perm = tmp.as_file().metadata()?.permissions();
            perm.set_readonly(true);
            tmp.as_file().set_permissions(perm)?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}

/// Preview or perform recovery for exactly one legacy record. `apply = true`
/// confirms that the operator has stopped Aura and has exclusive access to
/// the worktree, Git state and Aura home for the duration of this call.
/// Revalidation is defense in depth, not a lock against concurrent writers.
/// On failure, already published copies may remain; they are safe to retry.
pub fn migrate_task(workspace: &Path, id: &str, apply: bool) -> io::Result<TaskRepair> {
    require(safe_id(id), "invalid task id")?;
    let workspace = std::env::current_dir()?.join(workspace);
    no_links(&workspace)?;
    let root = workspace.canonicalize()?;
    no_links(&aura_config::AuraHome::resolve().map_err(io::Error::other)?.path)?;
    let store = local_dir(&root)?;
    for ancestor in store.ancestors() {
        require(!ancestor.join("HEAD").try_exists()? || !ancestor.join("objects").try_exists()?, "store inside Git metadata")?;
    }
    let name = format!("{id}.json");
    let rel = format!("{TASKS_DIR}/{name}");
    let legacy = root.join(&rel);
    let read = || -> io::Result<_> {
        no_links(&legacy)?;
        let mut dir = root.clone();
        for part in Path::new(&rel).iter() {
            let mut exact = false;
            for entry in fs::read_dir(&dir)? {
                if entry?.file_name() == part { exact = true; break; }
            }
            require(exact, "legacy path spelling mismatch")?;
            dir.push(part);
        }
        let m = fs::symlink_metadata(&legacy)?;
        require(m.is_file(), "not a regular legacy file")?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt;
          require(m.permissions().mode() & 0o7111 == 0, "unexpected legacy file mode")?; }
        Ok((fs::read(&legacy)?, m.permissions()))
    };
    let (original, permissions) = read()?;
    let record: TaskRecord = serde_json::from_slice(&original)?;
    require(record.view.id == id, "task record id mismatch")?;
    let restore = restore_bytes(&root, &rel)?;
    let report = TaskRepair {
        active: store.join(name),
        archive: store.join("originals").join(format!("{id}-{}.json", blake3::hash(&original).to_hex())),
        tracked: restore.is_some(), legacy: legacy.clone(),
    };
    check_copy(&report.archive, &original, true)?;
    check_copy(&report.active, &original, false)?;
    if apply {
        publish(&report.archive, &original, true)?;
        publish(&report.active, &original, false)?;
        require(local_dir(&root)? == store && check_copy(&report.archive, &original, true)? && check_copy(&report.active, &original, false)?, "recovery store changed")?;
        require(restore_bytes(&root, &rel)? == restore && read()? == (original.clone(), permissions.clone()), "task or Git state changed since inspection")?;
        if let Some(bytes) = restore {
            if bytes != original {
                let mut tmp = tempfile::NamedTempFile::new_in(root.join(TASKS_DIR))?;
                tmp.write_all(&bytes)?;
                tmp.as_file().set_permissions(permissions)?;
                tmp.as_file().sync_all()?;
                tmp.persist(&legacy)?;
            }
        } else {
            fs::remove_file(&legacy)?;
        }
    }
    Ok(report)
}
