//! Applying a hub's source delta (`crate::delta::pack`'s gzipped tar) on
//! top of a commit in the provider's clone, before a build of a dirty
//! tree.
//!
//! ## Invariants
//!
//! - Only regular files are written, each under the clone, at a path
//!   [`crate::delta::is_denied`] lets through: no `..`, no absolute path,
//!   nothing under `.git/`, `target/` and the rest, no `.env` file, and no
//!   file whose name looks like a secret ([`crate::delta::is_secret_name`]:
//!   private keys, `.netrc`, `*.pem` and the like). Any other entry fails
//!   the whole delta before anything is written.
//! - The `.aura-deleted` list removes files by the `is_denied` rule alone:
//!   deleting a secret-looking file sends nothing anywhere.
//! - A delta unpacks to at most [`MAX_UNPACKED`] bytes.
//! - Blocking IO: call it from `spawn_blocking`.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::delta::{is_denied, is_secret_name};

/// The entry naming the files the delta deletes.
pub const DELETED_LIST: &str = ".aura-deleted";
/// Most bytes a delta may unpack to.
pub const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

/// What a delta changes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Files to write, relative to the clone, with their bytes
    pub files: Vec<(PathBuf, Vec<u8>)>,
    /// Files to remove, relative to the clone
    pub deleted: Vec<PathBuf>,
}

/// Read `packed` into [`Changes`], refusing it whole on any entry the
/// rules above don't allow.
///
/// # Errors
/// Why the delta was refused.
pub fn read(packed: &[u8]) -> Result<Changes, String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(packed));
    let mut changes = Changes::default();
    let mut total = 0u64;
    let entries = archive
        .entries()
        .map_err(|e| format!("reading the delta: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("reading the delta: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("reading a delta path: {e}"))?
            .into_owned();
        if !entry.header().entry_type().is_file() {
            return Err(format!("{} isn't a regular file", path.display()));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED {
            return Err(format!(
                "the delta unpacks to more than {MAX_UNPACKED} bytes"
            ));
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        if path == Path::new(DELETED_LIST) {
            changes.deleted = deleted(&bytes)?;
            continue;
        }
        if is_denied(&path) || is_secret_name(&path) || path.as_os_str().is_empty() {
            return Err(format!("the delta may not write {}", path.display()));
        }
        changes.files.push((path, bytes));
    }
    Ok(changes)
}

/// The paths in a `.aura-deleted` list.
fn deleted(bytes: &[u8]) -> Result<Vec<PathBuf>, String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let path = PathBuf::from(line);
            if is_denied(&path) {
                Err(format!("the delta may not delete {line}"))
            } else {
                Ok(path)
            }
        })
        .collect()
}

/// Apply `changes` under `root`.
///
/// # Errors
/// A file can't be written or removed.
pub fn apply(root: &Path, changes: &Changes) -> Result<(), String> {
    for (path, bytes) in &changes.files {
        let full = root.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        // A symlink at the path would send the write elsewhere.
        if full
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            std::fs::remove_file(&full)
                .map_err(|e| format!("replacing {}: {e}", full.display()))?;
        }
        std::fs::write(&full, bytes).map_err(|e| format!("writing {}: {e}", full.display()))?;
    }
    for path in &changes.deleted {
        let full = root.join(path);
        match std::fs::remove_file(&full) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("removing {}: {err}", full.display())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gzipped tar of `files` (path, bytes) and a `deleted` list.
    fn packed(files: &[(&str, &[u8])], deleted: &str) -> Vec<u8> {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut archive = tar::Builder::new(encoder);
        for (path, bytes) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            // `set_path` refuses `..`; write the raw name as a hostile
            // archive would.
            let name = header.as_old_mut().name.as_mut();
            name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            archive.append(&header, *bytes).expect("append");
        }
        let mut header = tar::Header::new_gnu();
        header.set_size(deleted.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, DELETED_LIST, deleted.as_bytes())
            .expect("append list");
        archive.into_inner().expect("tar").finish().expect("gzip")
    }

    #[test]
    fn a_delta_writes_its_files_and_removes_the_deleted() {
        let root = tempfile::tempdir().expect("tempdir");
        std::fs::write(root.path().join("old.rs"), "old").expect("write");
        let changes = read(&packed(&[("src/new.rs", b"fn main() {}")], "old.rs\n")).expect("read");
        apply(root.path(), &changes).expect("apply");
        assert_eq!(
            std::fs::read_to_string(root.path().join("src/new.rs")).expect("new"),
            "fn main() {}"
        );
        assert!(!root.path().join("old.rs").exists());
    }

    #[test]
    fn a_delta_that_escapes_the_clone_or_writes_a_denied_file_is_refused_whole() {
        for bad in [
            "../outside",
            ".git/config",
            "target/debug/aura",
            ".env",
            "a/.env.local",
        ] {
            let delta = packed(&[("ok.rs", b"fine"), (bad, b"evil")], "");
            let err = read(&delta).expect_err(bad);
            assert!(err.contains("may not write"), "{bad}: {err}");
        }
        let err = read(&packed(&[], "../../etc/passwd\n")).expect_err("delete outside");
        assert!(err.contains("may not delete"), "{err}");
    }

    #[test]
    fn a_delta_writing_a_secret_looking_file_is_refused_whole() {
        let delta = packed(&[("ok.rs", b"fine"), ("keys/server.pem", b"KEY")], "");
        let err = read(&delta).expect_err("a key file");
        assert!(err.contains("may not write keys/server.pem"), "{err}");
        let changes = read(&packed(&[], "keys/old.pem\n")).expect("deleting is harmless");
        assert_eq!(changes.deleted, vec![PathBuf::from("keys/old.pem")]);
    }

    #[test]
    fn what_delta_rs_packs_reads_back() {
        let project = tempfile::tempdir().expect("tempdir");
        std::fs::write(project.path().join("a.txt"), "changed").expect("write");
        let delta = crate::delta::Delta {
            base_commit: "c".into(),
            files: vec![PathBuf::from("a.txt")],
            deleted: vec![PathBuf::from("gone.txt")],
        };
        let packed = crate::delta::pack(project.path(), &delta).expect("pack");
        let changes = read(&packed).expect("read");
        assert_eq!(
            changes.files,
            vec![(PathBuf::from("a.txt"), b"changed".to_vec())]
        );
        assert_eq!(changes.deleted, vec![PathBuf::from("gone.txt")]);
    }
}
