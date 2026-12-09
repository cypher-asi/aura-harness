//! A root in a temp folder.

use aura_core_notes::{NotePath, NoteRef, RootId};
use aura_store_notes::{Root, Roots};
use std::path::Path;
use tempfile::TempDir;

pub struct Fixture {
    pub dir: TempDir,
    pub roots: Roots,
}

impl Fixture {
    /// One root, `home`, in a fresh temp folder.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notes")).unwrap();
        let root = Root::new(root_id(), dir.path().join("notes"));
        Self {
            dir,
            roots: Roots::new(vec![root]),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.roots.all()[0].dir
    }

    pub fn root(&self) -> &Root {
        &self.roots.all()[0]
    }

    /// Write `bytes` at `path` in the root, making folders.
    pub fn put(&self, path: &str, bytes: impl AsRef<[u8]>) -> NoteRef {
        let file = self.root_dir().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
        note(path)
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root_dir().join(path)).unwrap()
    }
}

pub fn root_id() -> RootId {
    RootId::new("home").unwrap()
}

pub fn note(path: &str) -> NoteRef {
    NoteRef::new(root_id(), NotePath::new(path).unwrap())
}

pub fn path(path: &str) -> NotePath {
    NotePath::new(path).unwrap()
}
