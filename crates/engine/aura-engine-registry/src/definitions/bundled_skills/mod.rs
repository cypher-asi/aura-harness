//! The skills the built-in permanent agents ship with.
//!
//! Their folders live in this crate (`skills/<name>/SKILL.md` and
//! `references/...`) and are compiled in ([`table::FILES`]). At start-up
//! [`write_bundled_skills`] writes them to `<data_dir>/skills-bundled/`,
//! which the hub's skill loader reads as its bundled directory: the lowest
//! precedence, so a skill of the same name in the workspace or in
//! `~/.aura/skills` replaces a built-in one.
//!
//! # Invariants
//!
//! - The folder is the runtime's: each start rewrites a file whose bytes
//!   differ from the built-in one, and removes skill folders no built-in
//!   has any more. Edits belong in an override, not here.
//! - A file whose bytes already match is left alone, so a start with
//!   nothing new writes nothing.

use crate::error::AgentDefinitionError;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tracing::info;

mod table;

/// Where in the data directory the built-in skills are written.
pub const BUNDLED_SKILLS_DIR: &str = "skills-bundled";

/// Every built-in skill file: its path under the skills folder, and its
/// text.
#[must_use]
pub fn bundled_skill_files() -> &'static [(&'static str, &'static str)] {
    table::FILES
}

/// The names of the built-in skills.
#[must_use]
pub fn bundled_skill_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = table::FILES
        .iter()
        .filter_map(|(path, _)| path.split_once('/').map(|(name, _)| name))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Write the built-in skills to `<data_dir>/skills-bundled/`, bringing
/// it up to date (see the module's invariants). Returns the folder, for
/// the skill loader's bundled directory.
///
/// # Errors
/// When the folder or a file can't be written, or an old skill folder
/// can't be removed.
pub fn write_bundled_skills(data_dir: &Path) -> Result<PathBuf, AgentDefinitionError> {
    let root = data_dir.join(BUNDLED_SKILLS_DIR);
    let mut written = 0;
    for (relative, text) in table::FILES {
        let path = root.join(relative);
        if fs::read(&path).is_ok_and(|bytes| bytes == text.as_bytes()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            super::files::create_dir(parent)?;
        }
        super::files::write_file(&path, text)?;
        written += 1;
    }
    let removed = remove_retired(&root)?;
    if written > 0 || removed > 0 {
        info!(written, removed, dir = %root.display(), "Updated the built-in skills");
    }
    Ok(root)
}

/// Remove the folders under `root` that are no built-in skill's any
/// more. Returns how many.
fn remove_retired(root: &Path) -> Result<usize, AgentDefinitionError> {
    let current: HashSet<&str> = bundled_skill_names().into_iter().collect();
    let Ok(entries) = fs::read_dir(root) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let retired = name.to_str().is_none_or(|name| !current.contains(name));
        if retired && entry.path().is_dir() {
            fs::remove_dir_all(entry.path()).map_err(|source| AgentDefinitionError::WriteFile {
                path: entry.path(),
                source,
            })?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests;
