//! The roots: folders the user added to Notes, each under an id of
//! Aura's. Every note path is resolved here, and refused if it would
//! leave its root through a symlink.

use crate::error::{io, NotesStoreError, Result};
use aura_core_notes::{NotePath, NoteRef, RootId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A folder notes live in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    /// Aura's name for it
    pub id: RootId,
    /// The folder
    pub dir: PathBuf,
    /// What the list shows: the folder's name unless the user renamed it
    pub name: String,
}

impl Root {
    /// The root of `dir`, shown by its folder's name.
    #[must_use]
    pub fn new(id: RootId, dir: PathBuf) -> Self {
        let name = dir.file_name().map_or_else(
            || dir.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        Self { id, dir, name }
    }

    /// Where `path` is on disk, checked to stay inside the root: the
    /// deepest part of it that exists must resolve inside the root's
    /// folder, so a symlink can't lead out.
    ///
    /// # Errors
    /// [`NotesStoreError::OutsideRoot`] and IO failures.
    pub fn resolve(&self, path: &NotePath) -> Result<PathBuf> {
        let mut full = self.dir.clone();
        full.extend(path.components());
        let base = self
            .dir
            .canonicalize()
            .map_err(io("opening root", &self.dir))?;
        let existing = full
            .ancestors()
            .find(|candidate| candidate.exists())
            .unwrap_or(&self.dir);
        let real = existing.canonicalize().map_err(io("resolving", existing))?;
        if !real.starts_with(&base) {
            return Err(NotesStoreError::OutsideRoot(path.clone()));
        }
        Ok(full)
    }

    /// The note path of `file` on disk, if it is inside the root and has
    /// a valid note path.
    #[must_use]
    pub fn relative(&self, file: &Path) -> Option<NotePath> {
        let rest = file.strip_prefix(&self.dir).ok()?;
        let parts: Vec<String> = rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        NotePath::new(&parts.join("/")).ok()
    }
}

/// Every root, in the order the list shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roots {
    roots: Vec<Root>,
}

impl Roots {
    /// The roots `roots`.
    #[must_use]
    pub const fn new(roots: Vec<Root>) -> Self {
        Self { roots }
    }

    /// Every root.
    #[must_use]
    pub fn all(&self) -> &[Root] {
        &self.roots
    }

    /// The root `id`.
    ///
    /// # Errors
    /// [`NotesStoreError::UnknownRoot`].
    pub fn get(&self, id: &RootId) -> Result<&Root> {
        self.roots
            .iter()
            .find(|root| &root.id == id)
            .ok_or_else(|| NotesStoreError::UnknownRoot(id.clone()))
    }

    /// Where `note` is on disk.
    ///
    /// # Errors
    /// An unknown root, a path leaving its root, IO failures.
    pub fn resolve(&self, note: &NoteRef) -> Result<PathBuf> {
        self.get(&note.root)?.resolve(&note.path)
    }

    /// Add `root`, unless its id or folder is there already. Returns
    /// whether it was added.
    pub fn add(&mut self, root: Root) -> bool {
        let clash = self
            .roots
            .iter()
            .any(|have| have.id == root.id || have.dir == root.dir);
        if !clash {
            self.roots.push(root);
        }
        !clash
    }

    /// Take root `id` out of Notes; its folder is left alone.
    pub fn remove(&mut self, id: &RootId) -> Option<Root> {
        let at = self.roots.iter().position(|root| &root.id == id)?;
        Some(self.roots.remove(at))
    }

    /// A fresh id for a root shown as `name`: its name as a slug, then
    /// `-2`, `-3`, ... until free.
    ///
    /// # Errors
    /// None in practice: the slug is always a valid id.
    pub fn fresh_id(&self, name: &str) -> Result<RootId> {
        let slug: String = name
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let slug: String = slug.trim_matches('-').chars().take(48).collect();
        let stem = if slug.is_empty() {
            "notes".to_owned()
        } else {
            slug
        };
        let mut n = 1_u32;
        loop {
            let id = if n == 1 {
                RootId::new(stem.clone())?
            } else {
                RootId::new(format!("{stem}-{n}"))?
            };
            if self.get(&id).is_err() {
                return Ok(id);
            }
            n += 1;
        }
    }

    /// The root holding the file `path` on disk, and its note path.
    #[must_use]
    pub fn locate(&self, path: &Path) -> Option<NoteRef> {
        self.roots.iter().find_map(|root| {
            root.relative(path)
                .map(|note| NoteRef::new(root.id.clone(), note))
        })
    }
}
