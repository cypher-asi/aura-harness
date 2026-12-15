//! Per-workspace runtime records. The checkout is a read-only legacy layer.

use super::{TaskRecord, TASKS_DIR};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// Resolve an absolute directory even if its final components do not exist.
/// Do not follow a dangling link or create anything while deciding safety.
fn resolved(dir: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(dir) {
        Ok(_) => dir.canonicalize(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let Some(Component::Normal(name)) = dir.components().next_back() else {
                return Err(e);
            };
            Ok(resolved(dir.parent().ok_or(e)?)?.join(name))
        }
        Err(e) => Err(e),
    }
}

/// `AURA_HOME/task-history/<hash of canonical workspace path>`. Worktrees
/// with distinct roots get independent histories, and path aliases share one.
/// Validates the writable record directory without creating it.
pub(crate) fn writable_task_record_dir(workspace: &Path) -> io::Result<PathBuf> {
    #[cfg(not(test))]
    let home = aura_config::AuraHome::resolve()
        .map_err(io::Error::other)?
        .path;
    #[cfg(test)]
    let home = {
        // Task boards run on multiple threads. Never mutate the process env
        // or fall back to the developer's actual task history in unit tests.
        static HOME: std::sync::LazyLock<tempfile::TempDir> =
            std::sync::LazyLock::new(|| tempfile::tempdir().expect("temporary task history"));
        std::env::var_os("AURA_TEST_TASK_HISTORY_HOME")
            .map_or_else(|| HOME.path().to_owned(), PathBuf::from)
    };
    local_dir_in(workspace, &home).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("task history under AURA_HOME {}: {e}", home.display()),
        )
    })
}

fn local_dir_in(workspace: &Path, home: &Path) -> io::Result<PathBuf> {
    let workspace = workspace.canonicalize()?;
    let home = resolved(home)?;
    let key = blake3::hash(workspace.as_os_str().as_encoded_bytes());
    let root = home.join("task-history");
    let dir = root.join(key.to_hex().as_str());
    if dir.starts_with(&workspace)
        || dir
            .ancestors()
            .any(|at| at.join(".git").symlink_metadata().is_ok())
    {
        return Err(io::Error::other(
            "task history directory inside a checkout or workspace",
        ));
    }
    for path in [&root, &dir] {
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_dir() => {
                return Err(io::Error::other("unsafe task history directory"))
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(dir)
}

pub(super) fn save(workspace: &Path, record: &TaskRecord) -> io::Result<()> {
    save_in(&writable_task_record_dir(workspace)?, record)
}

/// Legacy JSON is untrusted; never use its id as an arbitrary path.
pub(crate) fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        && !matches!(
            id.to_ascii_uppercase().as_bytes(),
            b"CON"
                | b"PRN"
                | b"AUX"
                | b"NUL"
                | [b'C', b'O', b'M', b'0'..=b'9']
                | [b'L', b'P', b'T', b'0'..=b'9']
        )
}

pub(super) fn save_in(dir: &Path, record: &TaskRecord) -> io::Result<()> {
    if !safe_id(&record.view.id) {
        return Err(io::Error::other("invalid task id"));
    }
    fs::create_dir_all(dir)?;
    let mut partial = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut partial, record)?;
    partial.flush()?;
    partial.persist(dir.join(format!("{}.json", record.view.id)))?;
    Ok(())
}

fn overlay(dir: &Path, records: &mut HashMap<String, TaskRecord>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || path.extension().is_none_or(|ext| ext != "json")
        {
            continue;
        }
        let Some(record) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<TaskRecord>(&b).ok())
        else {
            continue;
        };
        let id = &record.view.id;
        if safe_id(id) && path.file_stem().and_then(|s| s.to_str()) == Some(id.as_str()) {
            records.insert(id.clone(), record);
        }
    }
}

/// Local edits win by id, regardless of timestamp; ordering is by creation.
pub(crate) fn load_all(workspace: &Path) -> Vec<TaskRecord> {
    let mut by_id = HashMap::new();
    let legacy = workspace.join(TASKS_DIR);
    if [workspace.join(".aura"), legacy.clone()]
        .iter()
        .all(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
    {
        overlay(&legacy, &mut by_id);
    }
    match writable_task_record_dir(workspace) {
        Ok(local) => overlay(&local, &mut by_id),
        Err(error) => tracing::warn!(%error, "Cannot load local task history"),
    }
    let mut records: Vec<_> = by_id.into_values().collect();
    records.sort_by(|a, b| (b.created_ms, &b.view.id).cmp(&(a.created_ms, &a.view.id)));
    records
}
